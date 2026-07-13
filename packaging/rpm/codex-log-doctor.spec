Name: codex-log-doctor
Version: __VERSION__
Release: 1
Summary: Content-blind diagnostics for Codex SQLite logging
License: MIT OR Apache-2.0
URL: https://github.com/__REPOSITORY__
Source0: https://github.com/__REPOSITORY__/releases/download/v%{version}/codex-log-doctor-x86_64-unknown-linux-gnu.tar.gz
BuildArch: x86_64

%description
Local diagnostics, reversible maintenance, and benchmarks for Codex logging.

%prep
%setup -q -c -T
tar -xzf %{SOURCE0}

%build

%install
install -Dm0755 codex-log-doctor %{buildroot}%{_bindir}/codex-log-doctor
install -Dm0755 codex-log-agent %{buildroot}%{_bindir}/codex-log-agent
install -Dm0755 codex-log-bench %{buildroot}%{_bindir}/codex-log-bench

%files
%license LICENSE-MIT LICENSE-APACHE
%{_bindir}/codex-log-doctor
%{_bindir}/codex-log-agent
%{_bindir}/codex-log-bench

%changelog
* Mon Jul 13 2026 Codex Log Doctor contributors - __VERSION__-1
- Initial package
