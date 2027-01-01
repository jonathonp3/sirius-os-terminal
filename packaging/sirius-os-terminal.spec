%global debug_package %{nil}

# Replaced by scripts/build-srpm.sh. The source tarball keeps the raw Cargo
# version (which may contain a pre-release hyphen); RPM Version must not.
%global _capella_source_version @CAPELLA_VERSION@
%global _capella_rpm_version %(echo %{_capella_source_version} | tr '-' '.')

Name:           sirius-os-terminal
Version:        %{_capella_rpm_version}
Release:        1%{?dist}
Summary:        Native terminal emulator for Sirius OS
License:        MIT
URL:            https://github.com/jonathonp3/sirius-os-terminal
BuildArch:      x86_64

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  vte291-gtk4-devel

Source0:        sirius-os-terminal-%{_capella_source_version}.tar.gz
Source1:        sirius-os-terminal-%{_capella_source_version}-vendor.tar.xz

%description
Capella is the native terminal emulator for Sirius OS. It is a Rust GTK4
and libadwaita application using VTE for real shell sessions. It provides
GNOME-style tabs, copy and paste actions, persistent preferences, and a
selectable terminal color theme.

The package includes the capella application, desktop entry, scalable and
256px icons, AppStream metadata, license, and README.

%prep
%setup -q -n sirius-os-terminal-%{_capella_source_version}
tar -xJf %{SOURCE1}
mkdir -p .cargo
cat > .cargo/config.toml <<'EOF'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
EOF

%build
export CARGO_NET_OFFLINE=true
cargo build --release --locked --offline

%install
install -Dpm0755 target/release/capella %{buildroot}%{_bindir}/capella

install -Dpm0644 packaging/org.siriusos.Capella.desktop \
  %{buildroot}%{_datadir}/applications/org.siriusos.Capella.desktop
install -Dpm0644 packaging/org.siriusos.Capella.svg \
  %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.siriusos.Capella.svg
install -Dpm0644 packaging/org.siriusos.Capella.png \
  %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/org.siriusos.Capella.png
install -Dpm0644 packaging/org.siriusos.Capella.metainfo.xml \
  %{buildroot}%{_datadir}/metainfo/org.siriusos.Capella.metainfo.xml

%post
update-desktop-database -q %{_datadir}/applications 2>/dev/null || :
gtk-update-icon-cache -q %{_datadir}/icons/hicolor 2>/dev/null || :
appstreamcli refresh-cache --force 2>/dev/null || :

%postun
update-desktop-database -q %{_datadir}/applications 2>/dev/null || :
gtk-update-icon-cache -q %{_datadir}/icons/hicolor 2>/dev/null || :
appstreamcli refresh-cache --force 2>/dev/null || :

%files
%{_bindir}/capella
%{_datadir}/applications/org.siriusos.Capella.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.siriusos.Capella.svg
%{_datadir}/icons/hicolor/256x256/apps/org.siriusos.Capella.png
%{_datadir}/metainfo/org.siriusos.Capella.metainfo.xml
%license LICENSE
%doc README.md

%changelog
* Fri Jan 02 2027 Jonathon P <jonathon@sirius-os> - 0.2.4-1
- Add live agent support with per-window control sockets and an MCP stdio
  server for listing terminals, reading scrollback/selections, inspecting
  working directories, focusing tabs, creating shell tabs, and sending input.
- Resolve multiple command and normal instances through the active-window
  registry.

* Thu Jan 01 2027 Jonathon P <jonathon@sirius-os> - 0.2.3-1
- Restore keyboard focus to the terminal after copy/paste and context-menu
  actions, so Enter executes the pasted command instead of activating New Tab.

* Tue Dec 29 2026 Jonathon P <jonathon@sirius-os> - 0.2.1-1
- Add the GNOME-style terminal context menu, Search (Ctrl+Shift+F), Select None,
  and Reset and Clear actions.
- Save and restore all tabs, their working directories, and the selected tab.
- Remove the Grass theme.

* Mon Dec 28 2026 Jonathon P <jonathon@sirius-os> - 0.2.0-1
- Add selectable terminal color themes, applied live to all open terminals.
- Accept a command after -- and advertise it for xdg-terminal-exec.
- Switch packaging to an offline-buildable COPR RPM.
- Build with vendored Cargo dependencies for Fedora and Sirius OS.
