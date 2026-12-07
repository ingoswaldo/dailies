//! The session database's connection URL (EN-3), read back by a URL parser as a database
//! client would read it.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

use dailies_domain::database::{Login, Server, mysql_url};

#[test]
fn a_mysql_url_reads_back_with_its_user_password_host_port_and_database() {
    let login = Login {
        user: "sail user".to_owned(),
        password: "p@ss:w/rd?#%&=+ é".to_owned(),
    };
    let server = Server {
        host: "127.0.0.1".to_owned(),
        port: 3306,
    };

    let url = url::Url::parse(&mysql_url(&login, &server, "shop_feat_x")).unwrap();

    assert_eq!(url.scheme(), "mysql");
    assert_eq!(percent_decode(url.username()), "sail user");
    assert_eq!(percent_decode(url.password().unwrap()), "p@ss:w/rd?#%&=+ é");
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert_eq!(url.port(), Some(3306));
    assert_eq!(url.path(), "/shop_feat_x");
}

/// `text` with its `%XX` escapes turned back into bytes.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap();
            decoded.push(u8::from_str_radix(hex, 16).unwrap());
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).unwrap()
}

#[test]
fn a_server_reads_back_as_it_is_written_and_refuses_what_isnt_host_and_port() {
    let server = Server {
        host: "127.0.0.1".to_owned(),
        port: 3306,
    };

    assert_eq!(server.to_string().parse::<Server>().unwrap(), server);
    for text in ["127.0.0.1", ":3306", "db:port"] {
        assert!(text.parse::<Server>().is_err(), "{text}");
    }
}
