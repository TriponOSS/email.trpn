package main

import (
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

// Proton answers a challenged sign-in with the check's token in the response details, and the
// solved token goes back as headers. Both halves are checked here against a server that speaks
// the same shapes, so the flow is covered without an account.
func TestVerificationTransportCapturesAndAnswers(t *testing.T) {
	var retry http.Header
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasSuffix(r.URL.Path, "/challenged") {
			w.WriteHeader(http.StatusUnprocessableEntity)
			_, _ = io.WriteString(w, `{"Code":9001,"Error":"Human verification required",`+
				`"Details":{"HumanVerificationToken":"tok-1","HumanVerificationMethods":["captcha"]}}`)
			return
		}
		retry = r.Header.Clone()
		w.WriteHeader(http.StatusOK)
		_, _ = io.WriteString(w, `{"Code":1000}`)
	}))
	defer server.Close()

	transport := newVerificationTransport(http.DefaultTransport)

	req, err := http.NewRequest(http.MethodPost, server.URL+"/challenged", nil)
	if err != nil {
		t.Fatalf("building the request: %v", err)
	}
	res, err := transport.RoundTrip(req)
	if err != nil {
		t.Fatalf("the challenged request failed: %v", err)
	}
	if res.StatusCode != http.StatusUnprocessableEntity {
		t.Fatalf("status = %d, want 422", res.StatusCode)
	}
	// The body must survive being read for the challenge, or the API client sees an empty reply.
	body, err := io.ReadAll(res.Body)
	if err != nil || !strings.Contains(string(body), "9001") {
		t.Fatalf("the body was not handed back intact: %q (%v)", body, err)
	}

	pending := transport.pending()
	if pending == nil {
		t.Fatal("the challenge was not captured")
	}
	if pending.Token != "tok-1" {
		t.Errorf("token = %q, want tok-1", pending.Token)
	}
	if !strings.Contains(pending.URL, "tok-1") || !strings.Contains(pending.URL, "ForceWebMessaging=1") {
		t.Errorf("page url = %q, want the challenge page for tok-1", pending.URL)
	}
	if len(pending.Methods) != 1 || pending.Methods[0] != "captcha" {
		t.Errorf("methods = %v, want [captcha]", pending.Methods)
	}

	transport.answer("solved-1", "captcha")
	if transport.pending() != nil {
		t.Error("the challenge should be cleared once it is answered")
	}

	retryReq, err := http.NewRequest(http.MethodPost, server.URL+"/retry", nil)
	if err != nil {
		t.Fatalf("building the retry: %v", err)
	}
	if _, err := transport.RoundTrip(retryReq); err != nil {
		t.Fatalf("the retry failed: %v", err)
	}
	if got := retry.Get("x-pm-human-verification-token"); got != "solved-1" {
		t.Errorf("token header = %q, want solved-1", got)
	}
	if got := retry.Get("x-pm-human-verification-token-type"); got != "captcha" {
		t.Errorf("type header = %q, want captcha", got)
	}
}

// Proton's refusals are turned into something a person can act on, and the abuse limit is told
// apart from a plain challenge: retrying a limited account is what makes it worse.
func TestSignInErrorsExplainThemselves(t *testing.T) {
	cases := []struct {
		name string
		text string
		want string
	}{
		{
			name: "limited account",
			text: "422: Our systems detected unusual activity targeting your account. To protect you " +
				"from potential compromise, we have temporarily limited access to it.",
			want: "temporarily limited this account",
		},
		{
			name: "captcha",
			text: "422: For security reasons, please complete CAPTCHA. If you can't pass it, " +
				"please try updating your app",
			want: "without handing out a check page",
		},
		{
			name: "wrong password",
			text: "800: Invalid login credentials",
			want: "refused the account password",
		},
		{
			name: "anything else",
			text: "500: something new",
			want: "sign-in failed",
		},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got := signInError(errors.New(test.text)).Error()
			if !strings.Contains(got, test.want) {
				t.Errorf("error = %q, want it to mention %q", got, test.want)
			}
			if strings.Contains(got, "422:") {
				t.Errorf("error = %q, want Proton's raw text replaced", got)
			}
		})
	}
}

// A refusal that carries no challenge must not be reported as one.
func TestVerificationTransportIgnoresOtherRefusals(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusUnauthorized)
		_, _ = io.WriteString(w, `{"Code":800,"Error":"Invalid login credentials"}`)
	}))
	defer server.Close()

	transport := newVerificationTransport(http.DefaultTransport)
	req, _ := http.NewRequest(http.MethodPost, server.URL+"/auth", nil)
	if _, err := transport.RoundTrip(req); err != nil {
		t.Fatalf("the request failed: %v", err)
	}
	if transport.pending() != nil {
		t.Error("a plain refusal was reported as a challenge")
	}
}
