use std::{
  io::{self, Write as _},
  str::FromStr,
};

use color_eyre::eyre::Result;
use percent_encoding::percent_decode_str;

const URL_SCHEME: &str = "oracle://";

fn decode_url_component(s: &str) -> std::result::Result<String, String> {
  percent_decode_str(s)
    .decode_utf8()
    .map(|decoded| decoded.into_owned())
    .map_err(|_| "Invalid percent-encoding in Oracle connection URL".to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OracleProtocol {
  Tcp,
  Tcps,
}

pub struct OracleConnectOptions {
  user: Option<String>,
  password: Option<String>,
  host: String,
  port: Option<u16>,
  database: String,
  protocol: OracleProtocol,
}
impl OracleConnectOptions {
  fn new() -> Self {
    Self {
      user: None,
      password: None,
      host: "localhost".to_string(),
      port: Some(1521),
      database: "XE".to_string(),
      protocol: OracleProtocol::Tcp,
    }
  }

  fn get_connection_string(&self) -> String {
    let port = self.port.unwrap_or(1521u16);
    match self.protocol {
      OracleProtocol::Tcp => format!("//{}:{}/{}", self.host, port, self.database),
      OracleProtocol::Tcps => format!("tcps://{}:{}/{}", self.host, port, self.database),
    }
  }
  pub fn get_connection_options(
    &self,
  ) -> std::result::Result<(String, String, String, String, String), String> {
    let user = self.user.clone().ok_or("User is required for Oracle connection".to_string())?;
    let password =
      self.password.clone().ok_or("Password is required for Oracle connection".to_string())?;
    let connection_string = self.get_connection_string();
    Ok((
      user,
      password,
      connection_string,
      match self.port {
        Some(p) => p.to_string(),
        None => "NONE".to_string(),
      },
      self.database.clone(),
    ))
  }

  fn from_url(url: &str) -> std::result::Result<Self, String> {
    let rest = &url[URL_SCHEME.len()..];
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, remainder) = rest.split_at(authority_end);

    let (userinfo, host_port) = match authority.rsplit_once('@') {
      Some((userinfo, host_port)) => (Some(userinfo), host_port),
      None => (None, authority),
    };

    let (user, password) = match userinfo {
      Some(userinfo) => {
        let (user, password) = match userinfo.split_once(':') {
          Some((user, password)) => (user, Some(password)),
          None => (userinfo, None),
        };
        let user = Some(decode_url_component(user)?).filter(|u| !u.is_empty());
        let password = match password {
          Some(password) => Some(decode_url_component(password)?).filter(|p| !p.is_empty()),
          None => None,
        };
        (user, password)
      },
      None => (None, None),
    };

    let (host, port) = match host_port.strip_prefix('[') {
      Some(bracketed) => {
        let (host, after) =
          bracketed.split_once(']').ok_or("Invalid Oracle connection URL host".to_string())?;
        (host, after.strip_prefix(':'))
      },
      None => match host_port.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host_port, None),
      },
    };
    if host.is_empty() {
      return Err("Oracle connection URL is missing a host".to_string());
    }
    let port = match port {
      Some(port) => Some(port.parse().map_err(|_| "Invalid port".to_string())?),
      None => None,
    };

    let (path, query) = match remainder.split_once('?') {
      Some((path, query)) => (path, Some(query)),
      None => (remainder, None),
    };
    let service_name = decode_url_component(path.strip_prefix('/').unwrap_or(path))?;
    if service_name.is_empty() {
      return Err("Oracle connection URL is missing a service name".to_string());
    }
    if let Some(query) = query {
      let has_sslmode = query
        .split('&')
        .any(|param| param.split('=').next().is_some_and(|k| k.eq_ignore_ascii_case("sslmode")));
      if has_sslmode {
        return Err(
          "The sslmode URL parameter is not supported for Oracle, use --ssl-required".to_string(),
        );
      }
    }
    let database = match query {
      Some(query) => format!("{service_name}?{query}"),
      None => service_name,
    };

    Ok(OracleConnectOptions {
      user,
      password,
      host: host.to_string(),
      port,
      database,
      protocol: OracleProtocol::Tcp,
    })
  }

  pub fn build_connection_opts(args: crate::cli::Cli) -> Result<OracleConnectOptions> {
    match args.connection_url {
      Some(url) => {
        let mut opts =
          OracleConnectOptions::from_str(&url).map_err(|e| color_eyre::eyre::eyre!(e))?;

        if args.ssl_required {
          opts.protocol = OracleProtocol::Tcps;
        }

        // Username
        if opts.user.is_none() {
          if let Some(user) = args.user {
            opts.user = Some(user);
          } else {
            let mut user = String::new();
            print!("username: ");
            io::stdout().flush()?;
            io::stdin().read_line(&mut user)?;
            let user = user.trim();
            if !user.is_empty() {
              opts.user = Some(user.to_string());
            }
          }
        }

        // Password
        if opts.password.is_none() {
          if let Some(password) = args.password {
            opts.password = Some(password);
          } else {
            let password = rpassword::prompt_password(format!(
              "password for user {}: ",
              opts.user.clone().unwrap_or("".to_string())
            ))
            .unwrap();
            let password = password.trim();
            if !password.is_empty() {
              opts.password = Some(password.to_string());
            }
          }
        }

        Ok(opts)
      },
      None => {
        let mut opts = OracleConnectOptions::new();

        if args.ssl_required {
          opts.protocol = OracleProtocol::Tcps;
        }

        // Username
        if let Some(user) = args.user {
          opts.user = Some(user);
        } else {
          let mut user = String::new();
          print!("username: ");
          io::stdout().flush()?;
          io::stdin().read_line(&mut user)?;
          let user = user.trim();
          if !user.is_empty() {
            opts.user = Some(user.to_string());
          }
        }

        // Password
        if let Some(password) = args.password {
          opts.password = Some(password);
        } else {
          let password = rpassword::prompt_password(format!(
            "password for user {}: ",
            opts.user.clone().unwrap_or("".to_string())
          ))
          .unwrap();
          let password = password.trim();
          if !password.is_empty() {
            opts.password = Some(password.to_string());
          }
        }

        // Host
        if let Some(host) = args.host {
          opts.host = host;
        } else {
          let mut host = String::new();
          print!("host (ex. localhost): ");
          io::stdout().flush()?;
          io::stdin().read_line(&mut host)?;
          let host = host.trim();
          if !host.is_empty() {
            opts.host = host.to_string();
          }
        }

        // Port
        if let Some(port) = args.port {
          opts.port = Some(port);
        } else {
          let mut port = String::new();
          print!("port (ex. 1521): ");
          io::stdout().flush()?;
          io::stdin().read_line(&mut port)?;
          let port = port.trim();
          if !port.is_empty() {
            opts.port = Some(port.parse()?);
          }
        }

        // Database
        if let Some(database) = args.database {
          opts.database = database;
        } else {
          let mut database = String::new();
          print!("database (ex. mydb): ");
          io::stdout().flush()?;
          io::stdin().read_line(&mut database)?;
          let database = database.trim();
          if !database.is_empty() {
            opts.database = database.to_string();
          }
        }

        Ok(opts)
      },
    }
  }
}

impl FromStr for OracleConnectOptions {
  type Err = String;

  fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
    let s = s.trim();
    if s.get(..URL_SCHEME.len()).is_some_and(|scheme| scheme.eq_ignore_ascii_case(URL_SCHEME)) {
      return Self::from_url(s);
    }
    let s = s.trim_start_matches("jdbc:oracle:thin:").trim_start_matches("jdbc:");
    let easy_connect_separator = [("@//", OracleProtocol::Tcp), ("@tcps://", OracleProtocol::Tcps)]
      .into_iter()
      .filter_map(|(separator, protocol)| {
        s.rfind(separator).map(|index| (index, separator, protocol))
      })
      .max_by_key(|(index, _, _)| *index);

    let (auth_part, protocol, is_easy_connect, host_part) =
      if let Some((index, separator, protocol)) = easy_connect_separator {
        (&s[..index], protocol, true, &s[index + separator.len()..])
      } else {
        let (auth_part, host_part) =
          s.rsplit_once('@').ok_or("Invalid Oracle connection string format".to_string())?;
        (auth_part, OracleProtocol::Tcp, false, host_part)
      };

    let (user, password) = if auth_part.contains('/') {
      let (user, password) =
        auth_part.split_once('/').ok_or("Invalid Oracle connection string format".to_string())?;
      (Some(user.to_string()), Some(password.to_string()))
    } else if !auth_part.is_empty() {
      (Some(auth_part.to_string()), None)
    } else {
      (None, None)
    };

    let (host, port, database) = if is_easy_connect {
      let (host_port, database) = host_part
        .split_once('/')
        .ok_or("Invalid Oracle Easy Connect connection string format".to_string())?;

      let (host, port) = if host_port.contains(':') {
        let (host, port) = host_port
          .split_once(':')
          .ok_or("Invalid Oracle Easy Connect connection string format".to_string())?;
        let port = port.parse().map_err(|_| "Invalid port")?;
        (host.to_string(), Some(port))
      } else {
        (host_port.to_string(), None)
      };

      (host, port, database.to_string())
    } else {
      let parts = host_part.split(':').collect::<Vec<_>>();
      if parts.len() == 2 {
        (parts[0].to_string(), None, parts[1].to_string())
      } else if parts.len() == 3 {
        let port = parts[1].parse().map_err(|_| "Invalid port")?;
        (parts[0].to_string(), Some(port), parts[2].to_string())
      } else {
        return Err("Invalid Oracle SID connection string format".to_string());
      }
    };

    Ok(OracleConnectOptions { user, password, host, port, database, protocol })
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn test_oracle_connect_options_from_easy_connect_string() {
    let opts =
      OracleConnectOptions::from_str("jdbc:oracle:thin:user/p@ss@//localhost:1521/XE").unwrap();
    assert_eq!(opts.user, Some("user".to_string()));
    assert_eq!(opts.password, Some("p@ss".to_string()));
    assert_eq!(opts.host, "localhost");
    assert_eq!(opts.port, Some(1521));
    assert_eq!(opts.database, "XE");
  }

  #[test]
  fn test_oracle_connect_options_from_sid_string() {
    let opts =
      OracleConnectOptions::from_str("jdbc:oracle:thin:user/p@ss@localhost:1521:XE").unwrap();
    assert_eq!(opts.user, Some("user".to_string()));
    assert_eq!(opts.password, Some("p@ss".to_string()));
    assert_eq!(opts.host, "localhost");
    assert_eq!(opts.port, Some(1521));
    assert_eq!(opts.database, "XE");
  }

  #[test]
  fn test_oracle_connect_options_from_tcps_string() {
    let opts = OracleConnectOptions::from_str(
      "jdbc:oracle:thin:user/p@ss@tcps://localhost:1521/XE?wallet_location=/tmp/wallet",
    )
    .unwrap();
    assert_eq!(opts.password, Some("p@ss".to_string()));
    assert_eq!(opts.protocol, OracleProtocol::Tcps);
    assert_eq!(
      opts.get_connection_string(),
      "tcps://localhost:1521/XE?wallet_location=/tmp/wallet"
    );
  }

  #[test]
  fn test_oracle_connect_options_from_url() {
    let opts = OracleConnectOptions::from_str("oracle://user:PaSs+~0123@host:1521/db").unwrap();
    assert_eq!(opts.user, Some("user".to_string()));
    assert_eq!(opts.password, Some("PaSs+~0123".to_string()));
    assert_eq!(opts.host, "host");
    assert_eq!(opts.port, Some(1521));
    assert_eq!(opts.database, "db");
    assert_eq!(opts.protocol, OracleProtocol::Tcp);
    assert_eq!(opts.get_connection_string(), "//host:1521/db");
  }

  #[test]
  fn test_oracle_connect_options_from_url_decodes_credentials() {
    let opts =
      OracleConnectOptions::from_str("oracle://us%40er:p%40ss%3A%2Fw%25rd@host:1522/XEPDB1")
        .unwrap();
    assert_eq!(opts.user, Some("us@er".to_string()));
    assert_eq!(opts.password, Some("p@ss:/w%rd".to_string()));
    assert_eq!(opts.port, Some(1522));
    assert_eq!(opts.database, "XEPDB1");
  }

  #[test]
  fn test_oracle_connect_options_from_url_optional_parts() {
    let opts = OracleConnectOptions::from_str("oracle://user@host/db").unwrap();
    assert_eq!(opts.user, Some("user".to_string()));
    assert_eq!(opts.password, None);
    assert_eq!(opts.port, None);
    assert_eq!(opts.get_connection_string(), "//host:1521/db");

    let opts = OracleConnectOptions::from_str("oracle://host:1521/db").unwrap();
    assert_eq!(opts.user, None);
    assert_eq!(opts.password, None);
    assert_eq!(opts.host, "host");
  }

  #[test]
  fn test_oracle_connect_options_from_url_preserves_query() {
    let opts =
      OracleConnectOptions::from_str("oracle://user:pw@host:1521/db?wallet_location=/tmp/wallet")
        .unwrap();
    assert_eq!(opts.database, "db?wallet_location=/tmp/wallet");
    assert_eq!(opts.get_connection_string(), "//host:1521/db?wallet_location=/tmp/wallet");
  }

  #[test]
  fn test_oracle_connect_options_from_url_invalid() {
    assert!(OracleConnectOptions::from_str("oracle://user:pw@host:1521").is_err());
    assert!(OracleConnectOptions::from_str("oracle://user:pw@host:1521/").is_err());
    assert!(OracleConnectOptions::from_str("oracle://user:pw@host:abc/db").is_err());
    assert!(OracleConnectOptions::from_str("oracle://user:pw@:1521/db").is_err());
    assert!(OracleConnectOptions::from_str("oracle://user:pw@host/db?SSLMODE=require").is_err());
  }

  #[test]
  fn ssl_required_uses_tcps_and_preserves_parameters() {
    use clap::Parser;

    let args = crate::cli::Cli::parse_from([
      "rainfrog",
      "--url",
      "jdbc:oracle:thin:user/password@//localhost:1521/XE?wallet_location=/tmp/wallet",
      "--ssl-required",
    ]);
    let opts = OracleConnectOptions::build_connection_opts(args).unwrap();
    assert_eq!(
      opts.get_connection_string(),
      "tcps://localhost:1521/XE?wallet_location=/tmp/wallet"
    );
  }
}
