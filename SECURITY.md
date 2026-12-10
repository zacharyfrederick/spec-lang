# Security Policy

## Reporting a Vulnerability

If you discover a security vulnerability in `specc` (for example, codegen injection, path traversal in module loading, or panic/DoS on untrusted `.spec` input), please report it privately via **GitHub Security Advisories** ("Report a vulnerability" in the repository's **Security** tab) rather than opening a public issue.

Please include:
- A minimal `.spec` reproduction or command line invocation
- Your `specc --version` and OS/Rust version
- Expected vs. actual behavior

We will acknowledge reports within 72 hours and coordinate a fix before public disclosure.
