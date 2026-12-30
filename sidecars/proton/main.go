// Command proton-sidecar reaches Proton Mail for trpn.mail.
//
// Proton's API needs SRP login, key unlock, and OpenPGP for every read and write. That stack lives
// in Go (go-proton-api, gopenpgp), so the desktop app drives this program instead of linking it.
//
// Protocol: one JSON request per line on standard input, one JSON response per line on standard
// output, in order.
//
//	{"id":1,"command":"login","username":"me@proton.me","password":"…"}
//	{"id":2,"command":"mailboxes"}
//	{"id":3,"command":"messages","mailbox":"Inbox","limit":50}
//	{"id":4,"command":"read","messageId":"…"}
//	{"id":5,"command":"selftest"}
//
//	{"id":1,"ok":true,"result":{…}}
//	{"id":2,"ok":false,"error":"…"}
//
// Run it as: proton-sidecar --state ~/.local/share/trpn.mail/proton.json
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/ProtonMail/gluon/rfc822"
	proton "github.com/ProtonMail/go-proton-api"
	"github.com/ProtonMail/gopenpgp/v2/crypto"
	"github.com/emersion/go-message/mail"
)

type request struct {
	ID        int      `json:"id"`
	Command   string   `json:"command"`
	Username  string   `json:"username,omitempty"`
	Password  string   `json:"password,omitempty"`
	Mailbox   string   `json:"mailbox,omitempty"`
	Limit     int      `json:"limit,omitempty"`
	// Page walks towards older mail: 0 is the newest page, and each step goes one page further.
	Page      int      `json:"page,omitempty"`
	MessageID string   `json:"messageId,omitempty"`
	To        []string `json:"to,omitempty"`
	CC        []string `json:"cc,omitempty"`
	Subject   string   `json:"subject,omitempty"`
	Body      string   `json:"body,omitempty"`
	TwoFactor string   `json:"twoFactor,omitempty"`
	// MailboxPassword unlocks the keys when an account keeps it separate from the login password
	// (Proton calls this "two-password mode"); empty means the login password unlocks them.
	MailboxPassword string `json:"mailboxPassword,omitempty"`
	// HumanVerification carries the answer to Proton's challenge: the token the page produced,
	// plus the method it used (captcha, email, sms).
	HumanVerification challenge `json:"humanVerification,omitempty"`
	Read      *bool    `json:"read,omitempty"`
	Starred   *bool    `json:"starred,omitempty"`
	MoveFrom  string   `json:"moveFrom,omitempty"`
	MoveTo    string   `json:"moveTo,omitempty"`
}

type response struct {
	ID     int    `json:"id"`
	OK     bool   `json:"ok"`
	Error  string `json:"error,omitempty"`
	Result any    `json:"result,omitempty"`
}

// state is what survives between runs: the refresh token and the address to send from.
type state struct {
	Auth    proton.Auth `json:"auth"`
	Address string      `json:"address"`
}

type sidecar struct {
	manager   *proton.Manager
	client    *proton.Client
	auth      proton.Auth
	addressKR *crypto.KeyRing
	address   string
	statePath string

	// verification watches Proton's replies for a human-verification challenge, which the library
	// itself turns into a plain error before its own hooks can see the details.
	verification *verificationTransport
}

// challenge is what the app needs to show Proton's human-verification page.
type challenge struct {
	Token   string   `json:"token"`
	URL     string   `json:"url"`
	Methods []string `json:"methods"`
}

// apiHost is where Proton's API lives; the verification page is served from the same place.
const apiHost = "https://mail-api.proton.me"

// verificationPage is the page that shows the challenge and calls postMessageToParent when solved.
func verificationPage(token string) string {
	return apiHost + "/core/v4/captcha?Token=" + url.QueryEscape(token) + "&ForceWebMessaging=1"
}

// verificationTransport sits under the API client so it sees every reply, including the ones the
// library turns into errors before any of its hooks run.
//
// Proton answers a challenged sign-in with a token in the response details; the token is what the
// verification page needs, and the page's answer is sent back on the following requests as headers.
type verificationTransport struct {
	base http.RoundTripper

	mu        sync.Mutex
	token     string
	method    string
	challenge *challenge
}

func newVerificationTransport(base http.RoundTripper) *verificationTransport {
	return &verificationTransport{base: base}
}

func (t *verificationTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	t.mu.Lock()
	token, method := t.token, t.method
	t.mu.Unlock()
	if token != "" {
		req.Header.Set("x-pm-human-verification-token", token)
		req.Header.Set("x-pm-human-verification-token-type", method)
	}

	res, err := t.base.RoundTrip(req)
	if err != nil || res == nil {
		return res, err
	}
	if os.Getenv("TRPN_PROTON_DEBUG") != "" {
		fmt.Fprintf(os.Stderr, "%s %s -> %d\n", req.Method, req.URL.Path, res.StatusCode)
	}
	if res.StatusCode < 400 {
		return res, nil
	}

	// Read the body to look for a challenge, then hand it back untouched.
	body, readErr := io.ReadAll(res.Body)
	_ = res.Body.Close()
	res.Body = io.NopCloser(bytes.NewReader(body))
	if readErr != nil {
		return res, nil
	}
	var payload struct {
		Details struct {
			HumanVerificationToken   string   `json:"HumanVerificationToken"`
			HumanVerificationMethods []string `json:"HumanVerificationMethods"`
		} `json:"Details"`
	}
	if json.Unmarshal(body, &payload) != nil || payload.Details.HumanVerificationToken == "" {
		return res, nil
	}
	t.mu.Lock()
	t.challenge = &challenge{
		Token:   payload.Details.HumanVerificationToken,
		URL:     verificationPage(payload.Details.HumanVerificationToken),
		Methods: payload.Details.HumanVerificationMethods,
	}
	t.mu.Unlock()
	return res, nil
}

// pending reports the challenge Proton asked for, if the last refusal carried one.
func (t *verificationTransport) pending() *challenge {
	t.mu.Lock()
	defer t.mu.Unlock()
	return t.challenge
}

// answer arms the transport with the token the verification page produced.
func (t *verificationTransport) answer(token, method string) {
	if token == "" {
		return
	}
	if method == "" {
		method = "captcha"
	}
	t.mu.Lock()
	defer t.mu.Unlock()
	t.token = token
	t.method = method
	t.challenge = nil
}

type mailbox struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Type  string `json:"type"`
	Color string `json:"color,omitempty"`
}

type message struct {
	ID      string   `json:"id"`
	Subject string   `json:"subject"`
	From    string   `json:"from"`
	To      []string `json:"to"`
	Time    int64    `json:"time"`
	Unread  bool     `json:"unread"`
	Labels  []string `json:"labels"`
}

func main() {
	statePath := flag.String("state", "", "file holding the Proton session between runs")
	flag.Parse()

	s := &sidecar{statePath: *statePath}
	s.verification = newVerificationTransport(proton.InsecureTransport())
	s.manager = proton.New(proton.WithAppVersion("Other"), proton.WithTransport(s.verification))

	scanner := bufio.NewScanner(os.Stdin)
	scanner.Buffer(make([]byte, 0, 64*1024), 8*1024*1024)
	out := bufio.NewWriter(os.Stdout)
	defer func() { _ = out.Flush() }()

	for scanner.Scan() {
		line := strings.TrimSpace(scanner.Text())
		if line == "" {
			continue
		}
		var req request
		if err := json.Unmarshal([]byte(line), &req); err != nil {
			write(out, response{ID: 0, Error: fmt.Sprintf("unreadable request: %v", err)})
			continue
		}
		result, err := s.handle(req)
		if err != nil {
			write(out, response{ID: req.ID, Error: err.Error()})
			continue
		}
		write(out, response{ID: req.ID, OK: true, Result: result})
	}
}

func write(out *bufio.Writer, res response) {
	encoded, err := json.Marshal(res)
	if err != nil {
		encoded = []byte(fmt.Sprintf(`{"id":%d,"ok":false,"error":"response could not be encoded"}`, res.ID))
	}
	_, _ = out.Write(encoded)
	_ = out.WriteByte('\n')
	_ = out.Flush()
}

func (s *sidecar) handle(req request) (any, error) {
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()

	switch req.Command {
	case "selftest":
		return selftest()
	case "login":
		return s.login(
			ctx,
			req.Username,
			req.Password,
			req.TwoFactor,
			req.MailboxPassword,
			req.HumanVerification,
		)
	case "resume":
		return s.resume(ctx)
	case "mailboxes":
		return s.mailboxes(ctx)
	case "messages":
		return s.messages(ctx, req.Mailbox, req.Limit, req.Page)
	case "read":
		return s.read(ctx, req.MessageID)
	case "send":
		return s.send(ctx, req)
	case "flags":
		return s.flags(ctx, req)
	case "move":
		return s.move(ctx, req)
	case "delete":
		return s.delete(ctx, req.MessageID)
	default:
		return nil, fmt.Errorf("unknown command %q", req.Command)
	}
}

// selftest proves the crypto layer works without touching the network.
func selftest() (any, error) {
	key, err := crypto.GenerateKey("trpn.mail selftest", "selftest@trpn.mail", "x25519", 0)
	if err != nil {
		return nil, fmt.Errorf("generate key: %w", err)
	}
	locked, err := key.Lock([]byte("passphrase"))
	if err != nil {
		return nil, fmt.Errorf("lock key: %w", err)
	}
	unlocked, err := locked.Unlock([]byte("passphrase"))
	if err != nil {
		return nil, fmt.Errorf("unlock key: %w", err)
	}
	ring, err := crypto.NewKeyRing(unlocked)
	if err != nil {
		return nil, fmt.Errorf("keyring: %w", err)
	}
	encrypted, err := ring.Encrypt(crypto.NewPlainMessage([]byte("trpn.mail")), nil)
	if err != nil {
		return nil, fmt.Errorf("encrypt: %w", err)
	}
	decrypted, err := ring.Decrypt(encrypted, nil, 0)
	if err != nil {
		return nil, fmt.Errorf("decrypt: %w", err)
	}
	if string(decrypted.GetBinary()) != "trpn.mail" {
		return nil, errors.New("the round trip changed the message")
	}
	if _, err := locked.Unlock([]byte("wrong")); err == nil {
		return nil, errors.New("a wrong passphrase unlocked the key")
	}
	return map[string]any{"crypto": "ok"}, nil
}

// login signs in, unlocks the address keys, and remembers the session.
func (s *sidecar) login(
	ctx context.Context,
	username, password, twoFactor, mailboxPassword string,
	verification challenge,
) (any, error) {
	if username == "" || password == "" {
		return nil, errors.New("login needs a username and a password")
	}
	if verification.Token != "" {
		method := "captcha"
		if len(verification.Methods) > 0 {
			method = verification.Methods[0]
		}
		s.verification.answer(verification.Token, method)
	}
	client, auth, err := s.manager.NewClientWithLogin(ctx, username, []byte(password))
	if err != nil {
		// A challenge is not a failure: hand the page to the app so a person can answer it.
		if pending := s.verification.pending(); pending != nil {
			return map[string]any{"humanVerification": pending}, nil
		}
		return nil, signInError(err)
	}
	s.client = client
	s.auth = auth
	keyPassword := password
	if mailboxPassword != "" {
		keyPassword = mailboxPassword
	}
	if auth.TwoFA.Enabled&proton.HasTOTP != 0 {
		if twoFactor == "" {
			return nil, errors.New(
				"this account uses two-factor sign-in; sign in again with the six-digit code")
		}
		if err := client.Auth2FA(ctx, proton.Auth2FAReq{TwoFactorCode: twoFactor}); err != nil {
			return nil, fmt.Errorf("the two-factor code was refused: %w", err)
		}
	}
	if err := s.unlock(ctx, []byte(keyPassword)); err != nil {
		return nil, err
	}
	if err := s.save(); err != nil {
		return nil, err
	}
	return s.summary(ctx)
}

// resume reconnects with the stored refresh token, so a password is only needed once.
func (s *sidecar) resume(ctx context.Context) (any, error) {
	stored, err := s.load()
	if err != nil {
		return nil, err
	}
	if stored.Auth.RefreshToken == "" {
		return nil, errors.New("no Proton session is stored; sign in first")
	}
	client, auth, err := s.manager.NewClientWithRefresh(ctx, stored.Auth.UID, stored.Auth.RefreshToken)
	if err != nil {
		return nil, fmt.Errorf("the stored Proton session expired: %w", err)
	}
	s.client = client
	s.auth = auth
	s.address = stored.Address
	if err := s.save(); err != nil {
		return nil, err
	}
	return map[string]any{"address": s.address}, nil
}

func (s *sidecar) summary(ctx context.Context) (any, error) {
	addresses, err := s.client.GetAddresses(ctx)
	if err != nil {
		return nil, fmt.Errorf("reading addresses: %w", err)
	}
	sendable := make([]string, 0, len(addresses))
	for _, address := range addresses {
		if address.Send {
			sendable = append(sendable, address.Email)
		}
	}
	if s.address == "" && len(sendable) > 0 {
		s.address = sendable[0]
	}
	return map[string]any{
		"address":   s.address,
		"addresses": sendable,
	}, nil
}

// signInError turns Proton's own words into something a user can act on.
func signInError(err error) error {
	text := err.Error()
	switch {
	// Proton's own abuse protection: the account is limited, and no amount of retrying helps.
	case strings.Contains(text, "unusual activity"),
		strings.Contains(text, "temporarily limited"):
		return errors.New(
			"Proton has temporarily limited this account after unusual activity. Sign in at " +
				"https://account.proton.me in a browser to check it, and appeal at " +
				"https://proton.me/support/appeal-abuse if the limit does not lift")
	case strings.Contains(text, "CAPTCHA"):
		// No check page came with it, so there is nothing for the app to show.
		return errors.New(
			"Proton asked for a CAPTCHA without handing out a check page. Sign in at " +
				"https://account.proton.me in a browser on this network, then try again")
	case strings.Contains(text, "Invalid login credentials"),
		strings.Contains(text, "800"),
		strings.Contains(text, "401"):
		return fmt.Errorf("Proton refused the account password (check it, and use the account "+
			"password rather than a mailbox password): %w", err)
	case strings.Contains(text, "9001"), strings.Contains(text, "human verification"):
		return fmt.Errorf("Proton wants human verification for this address: %w", err)
	}
	return fmt.Errorf("sign-in failed: %w", err)
}

// unlock opens the account and address keys.
//
// Keys are locked with the password stretched by the account's own salt, not the password itself,
// and the library's Unlock does that derivation's companion work: it opens the user keys and then
// every address keyring that the user keyring can reach.
func (s *sidecar) unlock(ctx context.Context, password []byte) error {
	user, err := s.client.GetUser(ctx)
	if err != nil {
		return fmt.Errorf("reading the account: %w", err)
	}
	salts, err := s.client.GetSalts(ctx)
	if err != nil {
		return fmt.Errorf("reading the key salts: %w", err)
	}
	keyPass, err := salts.SaltForKey(password, user.Keys.Primary().ID)
	if err != nil {
		return fmt.Errorf("deriving the key passphrase: %w", err)
	}
	addresses, err := s.client.GetAddresses(ctx)
	if err != nil {
		return fmt.Errorf("reading addresses: %w", err)
	}
	userKR, addressKRs, err := proton.Unlock(user, addresses, keyPass)
	if err != nil {
		return fmt.Errorf("unlocking the account keys: %w", err)
	}

	// One ring holding every address's keys: incoming mail is encrypted to the address it was sent
	// to, and a message for an alias must still open.
	merged, err := crypto.NewKeyRing(nil)
	if err != nil {
		return fmt.Errorf("keyring: %w", err)
	}
	for _, key := range userKR.GetKeys() {
		if err := merged.AddKey(key); err != nil {
			return fmt.Errorf("adding an account key: %w", err)
		}
	}
	for _, ring := range addressKRs {
		for _, key := range ring.GetKeys() {
			if err := merged.AddKey(key); err != nil {
				return fmt.Errorf("adding an address key: %w", err)
			}
		}
	}
	if merged.CountDecryptionEntities() == 0 {
		return errors.New("no key could be unlocked: check the account password, and note that an " +
			"account with two-factor sign-in may use a separate mailbox password for its keys")
	}
	s.addressKR = merged

	s.address = ""
	for _, address := range addresses {
		if address.Send {
			s.address = address.Email
			break
		}
	}
	if s.address == "" && len(addresses) > 0 {
		s.address = addresses[0].Email
	}
	return nil
}

func (s *sidecar) ready() error {
	if s.client == nil {
		return errors.New("not signed in to Proton")
	}
	return nil
}

func (s *sidecar) mailboxes(ctx context.Context) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	labels, err := s.client.GetLabels(ctx, proton.LabelTypeFolder, proton.LabelTypeSystem)
	if err != nil {
		return nil, fmt.Errorf("reading mailboxes: %w", err)
	}
	out := make([]mailbox, 0, len(labels))
	for _, label := range labels {
		kind := "folder"
		if label.Type == proton.LabelTypeSystem {
			kind = "system"
		}
		out = append(out, mailbox{ID: label.ID, Name: label.Name, Type: kind, Color: label.Color})
	}
	return out, nil
}

func (s *sidecar) messages(ctx context.Context, mailboxName string, limit, page int) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if limit <= 0 {
		limit = 50
	}
	if page < 0 {
		page = 0
	}
	filter := proton.MessageFilter{}
	if mailboxName != "" {
		labels, err := s.client.GetLabels(ctx, proton.LabelTypeFolder, proton.LabelTypeSystem)
		if err != nil {
			return nil, fmt.Errorf("reading mailboxes: %w", err)
		}
		for _, label := range labels {
			if strings.EqualFold(label.Name, mailboxName) {
				filter.LabelID = label.ID
				break
			}
		}
		if filter.LabelID == "" {
			return nil, fmt.Errorf("no mailbox named %q", mailboxName)
		}
	}
	// Page through the mailbox rather than reading all of it, so older mail can be walked.
	metadata, err := s.client.GetMessageMetadataPage(ctx, page, limit, filter)
	if err != nil {
		return nil, fmt.Errorf("reading messages: %w", err)
	}
	out := make([]message, 0, limit)
	for _, meta := range metadata {
		if len(out) >= limit {
			break
		}
		from := ""
		if meta.Sender != nil {
			from = meta.Sender.Address
		}
		to := make([]string, 0, len(meta.ToList))
		for _, address := range meta.ToList {
			to = append(to, address.Address)
		}
		out = append(out, message{
			ID:      meta.ID,
			Subject: meta.Subject,
			From:    from,
			To:      to,
			Time:    meta.Time,
			Unread:  bool(meta.Unread),
			Labels:  meta.LabelIDs,
		})
	}
	return out, nil
}

func (s *sidecar) read(ctx context.Context, messageID string) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if messageID == "" {
		return nil, errors.New("read needs a messageId")
	}
	if s.addressKR == nil {
		return nil, errors.New("the account keys are locked: sign in with the password first")
	}
	full, err := s.client.GetFullMessage(ctx, messageID, proton.NewSequentialScheduler(), proton.NewDefaultAttachmentAllocator())
	if err != nil {
		return nil, fmt.Errorf("reading the message: %w", err)
	}
	body, err := full.Message.Decrypt(s.addressKR)
	if err != nil {
		return nil, fmt.Errorf("decrypting the message: %w", err)
	}
	attachments := make([]map[string]any, 0, len(full.Attachments))
	for _, attachment := range full.Attachments {
		attachments = append(attachments, map[string]any{
			"name": attachment.Name,
			"mime": string(attachment.MIMEType),
			"size": attachment.Size,
		})
	}
	to := make([]string, 0, len(full.ToList))
	for _, address := range full.ToList {
		to = append(to, address.Address)
	}
	from := ""
	if full.Sender != nil {
		from = full.Sender.Address
	}
	return map[string]any{
		"id":          full.ID,
		"subject":     full.Subject,
		"from":        from,
		"to":          to,
		"time":        full.Time,
		"mimeType":    string(full.MIMEType),
		"body":        string(body),
		"attachments": attachments,
	}, nil
}

// labelID finds a mailbox by its name.
func (s *sidecar) labelID(ctx context.Context, name string) (string, error) {
	labels, err := s.client.GetLabels(ctx, proton.LabelTypeFolder, proton.LabelTypeSystem)
	if err != nil {
		return "", fmt.Errorf("reading mailboxes: %w", err)
	}
	for _, label := range labels {
		if strings.EqualFold(label.Name, name) {
			return label.ID, nil
		}
	}
	return "", fmt.Errorf("no mailbox named %q", name)
}

// flags marks a message read, unread, starred or unstarred.
func (s *sidecar) flags(ctx context.Context, req request) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if req.MessageID == "" {
		return nil, errors.New("flags needs a messageId")
	}
	if req.Read != nil {
		if *req.Read {
			if err := s.client.MarkMessagesRead(ctx, req.MessageID); err != nil {
				return nil, fmt.Errorf("marking the message read: %w", err)
			}
		} else if err := s.client.MarkMessagesUnread(ctx, req.MessageID); err != nil {
			return nil, fmt.Errorf("marking the message unread: %w", err)
		}
	}
	if req.Starred != nil {
		// Proton's own clients address Starred by its fixed id, not by its translated name.
		if *req.Starred {
			err := s.client.LabelMessages(ctx, []string{req.MessageID}, proton.StarredLabel)
			if err != nil {
				return nil, fmt.Errorf("changing the star: %w", err)
			}
		} else {
			err := s.client.UnlabelMessages(ctx, []string{req.MessageID}, proton.StarredLabel)
			if err != nil {
				return nil, fmt.Errorf("changing the star: %w", err)
			}
		}
	}
	return map[string]any{"id": req.MessageID}, nil
}

// move relabels a message from one mailbox to another, which is how Proton moves mail.
func (s *sidecar) move(ctx context.Context, req request) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if req.MessageID == "" || req.MoveTo == "" {
		return nil, errors.New("move needs a messageId and moveTo")
	}
	target, err := s.labelID(ctx, req.MoveTo)
	if err != nil {
		return nil, err
	}
	if err := s.client.LabelMessages(ctx, []string{req.MessageID}, target); err != nil {
		return nil, fmt.Errorf("moving the message: %w", err)
	}
	if req.MoveFrom != "" {
		source, err := s.labelID(ctx, req.MoveFrom)
		if err == nil && source != target {
			if err := s.client.UnlabelMessages(ctx, []string{req.MessageID}, source); err != nil {
				return nil, fmt.Errorf("leaving the old mailbox: %w", err)
			}
		}
	}
	return map[string]any{"id": req.MessageID}, nil
}

// delete removes a message.
func (s *sidecar) delete(ctx context.Context, messageID string) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if messageID == "" {
		return nil, errors.New("delete needs a messageId")
	}
	if err := s.client.DeleteMessage(ctx, messageID); err != nil {
		return nil, fmt.Errorf("deleting the message: %w", err)
	}
	return map[string]any{"id": messageID}, nil
}

// send creates a draft from the composed fields, packages it for every recipient, and submits it.
//
// Proton encrypts to internal addresses with their published key; a recipient without a key gets
// the message in the clear, which is what Proton's own clients do for external addresses.
func (s *sidecar) send(ctx context.Context, req request) (any, error) {
	if err := s.ready(); err != nil {
		return nil, err
	}
	if len(req.To) == 0 {
		return nil, errors.New("send needs at least one recipient")
	}
	if s.address == "" {
		return nil, errors.New("this account has no sending address")
	}
	if s.addressKR == nil {
		return nil, errors.New("the account keys are locked: sign in with the password first")
	}

	to := make([]*mail.Address, 0, len(req.To))
	for _, address := range req.To {
		to = append(to, &mail.Address{Address: strings.TrimSpace(address)})
	}
	cc := make([]*mail.Address, 0, len(req.CC))
	for _, address := range req.CC {
		cc = append(cc, &mail.Address{Address: strings.TrimSpace(address)})
	}

	draft, err := s.client.CreateDraft(ctx, s.addressKR, proton.CreateDraftReq{
		Message: proton.DraftTemplate{
			Subject:  req.Subject,
			Sender:   &mail.Address{Address: s.address},
			ToList:   to,
			CCList:   cc,
			Body:     req.Body,
			MIMEType: rfc822.TextPlain,
		},
	})
	if err != nil {
		return nil, fmt.Errorf("creating the draft: %w", err)
	}

	recipients := append(append([]string{}, req.To...), req.CC...)
	prefs := make(map[string]proton.SendPreferences, len(recipients))
	for _, address := range recipients {
		address = strings.TrimSpace(address)
		keys, recipient, err := s.client.GetPublicKeys(ctx, address)
		if err != nil {
			return nil, fmt.Errorf("looking up the keys for %s: %w", address, err)
		}
		pref := proton.SendPreferences{
			Encrypt:          recipient == proton.RecipientTypeInternal,
			SignatureType:    proton.DetachedSignature,
			EncryptionScheme: proton.InternalScheme,
			MIMEType:         rfc822.TextPlain,
		}
		if pref.Encrypt {
			ring, err := keys.GetKeyRing()
			if err != nil {
				return nil, fmt.Errorf("reading the keys for %s: %w", address, err)
			}
			pref.PubKey = ring
		} else {
			pref.EncryptionScheme = proton.ClearScheme
		}
		prefs[address] = pref
	}

	outgoing := proton.SendDraftReq{}
	if err := outgoing.AddTextPackage(
		s.addressKR,
		req.Body,
		rfc822.TextPlain,
		prefs,
		map[string]*crypto.SessionKey{},
	); err != nil {
		return nil, fmt.Errorf("packaging the message: %w", err)
	}
	sent, err := s.client.SendDraft(ctx, draft.ID, outgoing)
	if err != nil {
		return nil, fmt.Errorf("sending: %w", err)
	}
	return map[string]any{"id": sent.ID}, nil
}

func (s *sidecar) save() error {
	if s.statePath == "" {
		return nil
	}
	encoded, err := json.Marshal(state{Auth: s.auth, Address: s.address})
	if err != nil {
		return fmt.Errorf("encoding the session: %w", err)
	}
	return os.WriteFile(s.statePath, encoded, 0o600)
}

func (s *sidecar) load() (state, error) {
	var stored state
	if s.statePath == "" {
		return stored, errors.New("no --state file was given")
	}
	raw, err := os.ReadFile(s.statePath)
	if err != nil {
		return stored, fmt.Errorf("reading the stored session: %w", err)
	}
	if err := json.Unmarshal(raw, &stored); err != nil {
		return stored, fmt.Errorf("the stored session is unreadable: %w", err)
	}
	return stored, nil
}
