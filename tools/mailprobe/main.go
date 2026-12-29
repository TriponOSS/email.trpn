// Command mailprobe signs in to a mail account and reports what the server answers, step by step.
//
// It mirrors the app's sync (CAPABILITY, LOGIN, LIST, SELECT, UID SEARCH, UID FETCH) and prints
// each result, so a server that the app cannot read can be diagnosed from its own replies. The
// password is never echoed or written anywhere.
//
//	go run ./tools/mailprobe
//
// Flags: -preset <id>, -host <imap:port>, -smtp <host:port>, -user <address>, -send (self-send).
package main

import (
	"bufio"
	"crypto/tls"
	"flag"
	"fmt"
	"net"
	"net/smtp"
	"os"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/emersion/go-imap/v2"
	"github.com/emersion/go-imap/v2/imapclient"
	"golang.org/x/term"
)

type preset struct {
	id       string
	label    string
	imapHost string
	imapPort int
	smtpHost string
	smtpPort int
	note     string
}

var presets = []preset{
	{"zoho", "Zoho Mail", "imap.zoho.com", 993, "smtp.zoho.com", 465, "enable IMAP and use an app password when 2FA is on"},
	{"zoho-eu", "Zoho Mail (Europe)", "imap.zoho.eu", 993, "smtp.zoho.eu", 465, "same, for an EU data centre"},
	{"zoho-in", "Zoho Mail (India)", "imap.zoho.in", 993, "smtp.zoho.in", 465, ""},
	{"gmail", "Google / Gmail", "imap.gmail.com", 993, "smtp.gmail.com", 465, "needs 2-Step Verification and an app password"},
	{"outlook", "Microsoft / Outlook", "outlook.office365.com", 993, "smtp.office365.com", 587, "app password when 2FA is on"},
	{"icloud", "Apple iCloud", "imap.mail.me.com", 993, "smtp.mail.me.com", 587, "needs an app-specific password"},
	{"yahoo", "Yahoo Mail", "imap.mail.yahoo.com", 993, "smtp.mail.yahoo.com", 465, "needs an app password"},
	{"fastmail", "Fastmail", "imap.fastmail.com", 993, "smtp.fastmail.com", 465, "needs an app password"},
	{"proton-bridge", "Proton Bridge (paid plans)", "127.0.0.1", 1143, "127.0.0.1", 1025, "Bridge must be running; any password"},
	{"custom", "Another server", "", 993, "", 465, ""},
}

func main() {
	presetID := flag.String("preset", "", "provider preset id")
	host := flag.String("host", "", "IMAP host:port")
	smtpAddr := flag.String("smtp", "", "SMTP host:port")
	user := flag.String("user", "", "login name or address")
	send := flag.Bool("send", false, "also send a test message to the account itself")
	flag.Parse()

	p := choosePreset(*presetID)
	imapTarget := *host
	if imapTarget == "" {
		if p.imapHost == "" {
			imapTarget = prompt("IMAP host:port", "imap.example.com:993")
		} else {
			imapTarget = net.JoinHostPort(p.imapHost, strconv.Itoa(p.imapPort))
		}
	}
	login := *user
	if login == "" {
		login = prompt("Address (or login name)", "")
	}
	password := secret("Password (not shown, not stored)")

	fmt.Printf("\nprovider: %s\n", p.label)
	if p.note != "" {
		fmt.Printf("note:     %s\n", p.note)
	}
	fmt.Printf("imap:     %s\nlogin:    %s\n\n", imapTarget, login)

	ok := probeIMAP(imapTarget, login, password)

	smtpTarget := *smtpAddr
	if smtpTarget == "" && p.smtpHost != "" {
		smtpTarget = net.JoinHostPort(p.smtpHost, strconv.Itoa(p.smtpPort))
	}
	if smtpTarget != "" {
		probeSMTP(smtpTarget, login, password, *send)
	}

	if ok {
		fmt.Println("\nverdict: the server answered every step the app needs.")
	} else {
		fmt.Println("\nverdict: the server refused a step the app needs; see the FAIL lines above.")
	}
}

func choosePreset(id string) preset {
	if id != "" {
		for _, p := range presets {
			if p.id == id {
				return p
			}
		}
		fmt.Fprintf(os.Stderr, "unknown preset %q\n", id)
		os.Exit(2)
	}
	fmt.Println("Which provider?")
	for i, p := range presets {
		fmt.Printf("  %2d) %s\n", i+1, p.label)
	}
	choice := prompt("Number", "1")
	for i, p := range presets {
		if choice == fmt.Sprint(i+1) || choice == p.id {
			return p
		}
	}
	return presets[0]
}

func prompt(label, fallback string) string {
	fmt.Printf("%s: ", label)
	reader := bufio.NewReader(os.Stdin)
	line, err := reader.ReadString('\n')
	if err != nil && line == "" {
		if fallback != "" {
			return fallback
		}
		fmt.Fprintln(os.Stderr, "no input")
		os.Exit(2)
	}
	line = strings.TrimSpace(line)
	if line == "" {
		return fallback
	}
	return line
}

func secret(label string) string {
	if value := os.Getenv("TRPN_PROBE_PASSWORD"); value != "" {
		fmt.Printf("%s: (from TRPN_PROBE_PASSWORD)\n", label)
		return value
	}
	fmt.Printf("%s: ", label)
	if term.IsTerminal(int(os.Stdin.Fd())) {
		value, err := term.ReadPassword(int(os.Stdin.Fd()))
		fmt.Println()
		if err == nil {
			return string(value)
		}
	}
	reader := bufio.NewReader(os.Stdin)
	line, _ := reader.ReadString('\n')
	return strings.TrimSpace(line)
}

func probeIMAP(target, login, password string) bool {
	fmt.Println("== IMAP", target)
	ok := true

	client, err := imapclient.DialTLS(target, nil)
	if err != nil {
		fmt.Printf("FAIL connect: %v\n", err)
		return false
	}
	defer client.Close()
	fmt.Println("PASS connect and TLS handshake")

	caps, err := client.Capability().Wait()
	if err != nil {
		fmt.Printf("FAIL CAPABILITY: %v\n", err)
	} else {
		names := make([]string, 0, len(caps))
		for name := range caps {
			names = append(names, string(name))
		}
		sort.Strings(names)
		fmt.Printf("PASS CAPABILITY: %s\n", strings.Join(names, " "))
	}

	if err := client.Login(login, password).Wait(); err != nil {
		fmt.Printf("FAIL LOGIN: %v\n", err)
		fmt.Println("     the server refused these credentials; with two-factor sign-in on, most")
		fmt.Println("     providers need an app-specific password instead of the account password")
		return false
	}
	fmt.Println("PASS LOGIN")

	mailboxes, err := client.List("", "*", nil).Collect()
	if err != nil {
		fmt.Printf("FAIL LIST: %v\n", err)
		ok = false
	} else {
		names := make([]string, 0, len(mailboxes))
		for _, mailbox := range mailboxes {
			names = append(names, mailbox.Mailbox)
		}
		fmt.Printf("PASS LIST: %d mailboxes\n", len(names))
		for i, name := range names {
			if i == 20 {
				fmt.Printf("     … %d more\n", len(names)-i)
				break
			}
			fmt.Printf("     %s\n", name)
		}
	}

	selected, err := client.Select("INBOX", nil).Wait()
	if err != nil {
		fmt.Printf("FAIL SELECT INBOX: %v\n", err)
		return false
	}
	fmt.Printf("PASS SELECT INBOX: %d messages, uidvalidity %d, uidnext %d\n",
		selected.NumMessages, selected.UIDValidity, selected.UIDNext)

	// The app searches by uid; servers that refuse it are the ones to watch for.
	uids, searchErr := client.UIDSearch(&imap.SearchCriteria{}, nil).Wait()
	if searchErr != nil {
		fmt.Printf("FAIL UID SEARCH 1:*: %v\n", searchErr)
		fmt.Println("     the app falls back to a flag fetch here, so mail still syncs")
		ok = false
	} else {
		fmt.Printf("PASS UID SEARCH: %s\n", describeNumSet(uids.All, selected.NumMessages))
	}

	sequence, seqErr := client.Search(&imap.SearchCriteria{}, nil).Wait()
	if seqErr != nil {
		fmt.Printf("FAIL SEARCH ALL: %v\n", seqErr)
	} else {
		fmt.Printf("PASS SEARCH ALL: %s\n", describeNumSet(sequence.All, selected.NumMessages))
	}

	newest := newestUIDs(uids, selected.NumMessages, 5)
	if len(newest) > 0 {
		set := imap.UIDSet{}
		for _, uid := range newest {
			set.AddRange(uid, uid)
		}
		fetched, err := client.Fetch(set, &imap.FetchOptions{
			UID:          true,
			Flags:        true,
			Envelope:     true,
			RFC822Size:   true,
			InternalDate: true,
		}).Collect()
		if err != nil {
			fmt.Printf("FAIL UID FETCH: %v\n", err)
			ok = false
		} else {
			fmt.Printf("PASS UID FETCH: %d of the newest %d messages\n", len(fetched), len(newest))
			for _, message := range fetched {
				fmt.Printf("     uid %d  %s  %s  %d bytes  %s\n",
					message.UID,
					message.InternalDate.Format("2006-01-02 15:04"),
					subjectOf(message.Envelope),
					message.RFC822Size,
					fromOf(message.Envelope),
				)
			}
		}
	}

	if err := client.Logout().Wait(); err != nil {
		fmt.Printf("note LOGOUT: %v\n", err)
	}
	return ok
}

func newestUIDs(found *imap.SearchData, total uint32, count int) []imap.UID {
	uids := uidsOf(found, total)
	sort.Slice(uids, func(a, b int) bool { return uids[a] < uids[b] })
	if len(uids) > count {
		uids = uids[len(uids)-count:]
	}
	return uids
}

/// Every uid a search returned, whether the server answered with uids or sequence numbers.
func uidsOf(found *imap.SearchData, total uint32) []imap.UID {
	if found == nil || found.All == nil {
		return nil
	}
	switch set := found.All.(type) {
	case imap.UIDSet:
		uids, _ := set.Nums()
		return uids
	case imap.SeqSet:
		nums, _ := set.Nums()
		out := make([]imap.UID, 0, len(nums))
		for _, num := range nums {
			out = append(out, imap.UID(num))
		}
		return out
	}
	return make([]imap.UID, 0, total)
}

func describeNumSet(set imap.NumSet, total uint32) string {
	switch typed := set.(type) {
	case imap.UIDSet:
		uids, _ := typed.Nums()
		return fmt.Sprintf("%d of %d messages", len(uids), total)
	case imap.SeqSet:
		nums, _ := typed.Nums()
		return fmt.Sprintf("%d of %d messages", len(nums), total)
	}
	return "no messages"
}

func subjectOf(envelope *imap.Envelope) string {
	if envelope == nil || envelope.Subject == "" {
		return "(no subject)"
	}
	return envelope.Subject
}

func fromOf(envelope *imap.Envelope) string {
	if envelope == nil || len(envelope.From) == 0 {
		return "(unknown sender)"
	}
	address := envelope.From[0]
	if address.Name != "" {
		return fmt.Sprintf("%s <%s>", address.Name, address.Mailbox+"@"+address.Host)
	}
	return address.Mailbox + "@" + address.Host
}

func probeSMTP(target, login, password string, send bool) {
	fmt.Println("\n== SMTP", target)
	host, _, err := net.SplitHostPort(target)
	if err != nil {
		host = target
	}

	conn, err := dialSMTP(target)
	if err != nil {
		fmt.Printf("FAIL connect: %v\n", err)
		return
	}
	client, err := smtp.NewClient(conn, host)
	if err != nil {
		fmt.Printf("FAIL greeting: %v\n", err)
		return
	}
	defer client.Close()
	fmt.Println("PASS connect")

	if ok, _ := client.Extension("STARTTLS"); ok {
		if err := client.StartTLS(&tls.Config{ServerName: host}); err != nil {
			fmt.Printf("FAIL STARTTLS: %v\n", err)
			return
		}
		fmt.Println("PASS STARTTLS")
	}

	auth := smtp.PlainAuth("", login, password, host)
	if err := client.Auth(auth); err != nil {
		fmt.Printf("FAIL AUTH: %v\n", err)
		fmt.Println("     SMTP usually needs the same app password as IMAP")
		return
	}
	fmt.Println("PASS AUTH")

	if !send {
		fmt.Println("note: pass -send to also deliver a test message to this account")
		return
	}
	body := fmt.Sprintf("From: %s\r\nTo: %s\r\nSubject: trpn.mail probe\r\nDate: %s\r\n\r\n"+
		"Sent by the trpn.mail backend probe.\r\n",
		login, login, time.Now().Format(time.RFC1123Z))
	if err := client.Mail(login); err != nil {
		fmt.Printf("FAIL MAIL FROM: %v\n", err)
		return
	}
	if err := client.Rcpt(login); err != nil {
		fmt.Printf("FAIL RCPT TO: %v\n", err)
		return
	}
	writer, err := client.Data()
	if err != nil {
		fmt.Printf("FAIL DATA: %v\n", err)
		return
	}
	if _, err := writer.Write([]byte(body)); err != nil {
		fmt.Printf("FAIL write: %v\n", err)
		return
	}
	if err := writer.Close(); err != nil {
		fmt.Printf("FAIL send: %v\n", err)
		return
	}
	_ = client.Quit()
	fmt.Println("PASS sent a test message to the account; it should appear in the inbox")
}

func dialSMTP(target string) (net.Conn, error) {
	host, port, err := net.SplitHostPort(target)
	if err != nil {
		return nil, err
	}
	if port == "465" {
		return tls.Dial("tcp", net.JoinHostPort(host, port), &tls.Config{ServerName: host})
	}
	return net.DialTimeout("tcp", net.JoinHostPort(host, port), 20*time.Second)
}
