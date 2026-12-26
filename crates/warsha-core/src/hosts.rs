//! Remote hosts: what a person can enter, and what is refused.
//!
//! The rules are those of Govi's `GoviRemoteModels.swift`. No password or key is ever stored:
//! `ssh.exe`, the SSH agent and `~/.ssh/config` stay in charge.

pub mod ssh_config;

/// How to reach a host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transport {
    /// OpenSSH with the user's own configuration.
    #[default]
    Ssh,
    /// OpenSSH to a device of the user's tailnet.
    Tailscale,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Host {
    /// The name that Warsha shows.
    pub name: String,
    /// A host name, an IP address or an alias of `~/.ssh/config`.
    pub address: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// `ssh.exe` replaces `%d` and others in it, so write each `%` twice when passing it on.
    pub identity_file: Option<String>,
    /// `user@host:port`, separated by commas.
    pub jump_hosts: Option<String>,
    /// The folder to start in, on the host.
    pub folder: Option<String>,
    pub transport: Transport,
}

/// The field that cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    NoName,
    Name,
    Address,
    User,
    Port,
    IdentityFile,
    JumpHosts,
    Folder,
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoName => "Give this host a name.",
            Self::Name => "Use a shorter name without control characters.",
            Self::Address => {
                "Enter a host name, IP address or ~/.ssh/config alias, without spaces and not starting with “-”."
            }
            Self::User => "User names cannot contain spaces or start with “-”.",
            Self::Port => "Ports are 1 to 65535.",
            Self::IdentityFile => "Choose an identity file by its full path.",
            Self::JumpHosts => "Jump hosts look like user@host:port, separated by commas.",
            Self::Folder => "The remote folder is too long or has control characters.",
        })
    }
}

impl std::error::Error for Invalid {}

impl Host {
    /// The host without spaces around its values and without empty ones, or the first field that
    /// is wrong. Only such a host may reach `ssh.exe`, which would read a value like
    /// `-oProxyCommand=…` as an option that starts a program.
    pub fn checked(&self) -> Result<Self, Invalid> {
        let host = self.tidy();
        let is_text = |text: &str| text.len() <= 1024 && !text.contains(char::is_control);
        if host.name.is_empty() {
            return Err(Invalid::NoName);
        }
        if host.name.chars().count() > 128 || host.name.contains(is_hidden) {
            return Err(Invalid::Name);
        }
        if !is_address(&host.address) {
            return Err(Invalid::Address);
        }
        if host.user.as_deref().is_some_and(|user| !is_user(user)) {
            return Err(Invalid::User);
        }
        if host.port == Some(0) {
            return Err(Invalid::Port);
        }
        if (host.identity_file.as_deref()).is_some_and(|path| !is_text(path) || !is_full_path(path))
        {
            return Err(Invalid::IdentityFile);
        }
        if (host.jump_hosts.as_deref()).is_some_and(|all| !all.split(',').all(is_jump_host)) {
            return Err(Invalid::JumpHosts);
        }
        if host.folder.as_deref().is_some_and(|path| !is_text(path)) {
            return Err(Invalid::Folder);
        }
        Ok(host)
    }

    fn tidy(&self) -> Self {
        let clean = |value: &Option<String>| {
            let text = value.as_deref().unwrap_or_default().trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        // Tailscale knows the way to its devices.
        let ssh = self.transport == Transport::Ssh;
        Self {
            name: self.name.trim().to_owned(),
            address: self.address.trim().to_owned(),
            user: clean(&self.user),
            port: self.port.filter(|_| ssh),
            identity_file: clean(&self.identity_file).filter(|_| ssh),
            jump_hosts: clean(&self.jump_hosts).filter(|_| ssh),
            folder: clean(&self.folder).filter(|folder| folder != "~"),
            transport: self.transport,
        }
    }
}

/// Whether `ssh.exe` can only read this as a host.
fn is_address(text: &str) -> bool {
    is_word(text, "._-:%[]")
}

/// `DOMAIN\name` and `name@domain` are users too.
fn is_user(text: &str) -> bool {
    is_word(text, "._-+@\\") && !text.ends_with('\\')
}

/// `user@host:port`. Stricter than the host itself, as older versions of `ssh.exe` make a command
/// line of it.
fn is_jump_host(text: &str) -> bool {
    let (user, place) = match text.rsplit_once('@') {
        Some((user, place)) => (Some(user), place),
        None => (None, text),
    };
    let (address, port) = match place
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
    {
        Some((address, rest)) if is_word(address, ".:") => ("ipv6", rest),
        Some(_) => return false,
        None => place.split_at(place.find(':').unwrap_or(place.len())),
    };
    let is_port = |port: &str| port.parse::<u16>().is_ok_and(|port| port != 0);
    user.is_none_or(is_user)
        && is_word(address, "._-")
        && (port.is_empty() || port.strip_prefix(':').is_some_and(is_port))
}

fn is_word(text: &str, marks: &str) -> bool {
    let allowed = |c: char| c.is_alphanumeric() || marks.contains(c);
    !text.is_empty() && text.len() <= 253 && !text.starts_with('-') && text.chars().all(allowed)
}

/// Control characters, and those that turn the direction of the text around them.
fn is_hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A path of Windows, or one that starts in the home folder. The same on every system, as a
/// saved host must not depend on where it is read.
fn is_full_path(path: &str) -> bool {
    let drive =
        matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    drive
        || ["\\\\", "~/", "~\\"]
            .iter()
            .any(|start| path.starts_with(start))
}
