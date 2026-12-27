//! `swarm-agent check` (spec 0051): why this computer does not appear on its network's
//! page, in words an administrator can act on. A computer that cannot reach the site
//! cannot say so there.

/// What stands between this computer and its network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The site's name is not found.
    Name,
    /// Nothing answers at the address, or a firewall drops it.
    Address,
    /// Somebody in between shows a certificate of their own.
    Filter,
    /// The site answers, but the connection the agent needs is not let through.
    WebSocket,
    /// The clock is wrong enough for the certificate not to hold.
    Clock,
    /// No network has this code.
    Code,
    /// The network's administrator removed this computer.
    Removed,
    /// Its results were wrong too often.
    Blocked,
    Other,
}

/// Reads the error a connection ended with.
pub fn trouble(error: &str) -> Trouble {
    let e = error.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| e.contains(w));
    // The coordinator's own words first (crates/coordinator/src/ws.rs).
    if any(&["network does not exist"]) {
        Trouble::Code
    } else if any(&["removed from the network"]) {
        Trouble::Removed
    } else if any(&["device is blocked"]) {
        Trouble::Blocked
    } else if any(&["certificate expired", "not valid yet", "notvalidyet"]) {
        Trouble::Clock
    } else if any(&["certificate", "unknownissuer"]) {
        Trouble::Filter
    } else if any(&[
        "lookup address",
        "name or service not known",
        "no such host",
        "nodename nor servname",
        "name resolution",
    ]) {
        Trouble::Name
    } else if any(&["http error", "http format", "handshake"]) {
        Trouble::WebSocket
    } else if any(&[
        "refused",
        "timed out",
        "unreachable",
        "deadline",
        "os error",
    ]) {
        Trouble::Address
    } else {
        Trouble::Other
    }
}

/// What to tell the administrator: in Bulgarian, then in English.
pub fn advice(trouble: Trouble, host: &str) -> [String; 2] {
    let (bg, en) = match trouble {
        Trouble::Name => (
            "Адресът {} не се намира. Проверете дали компютърът има интернет и дали филтърът на училището не спира този адрес.",
            "The address {} is not found. Check that this computer has internet and that the school's filter does not block the address.",
        ),
        Trouble::Address => (
            "{} не отговаря. Проверете интернета и дали защитната стена пуска връзки към порт 443 на този адрес.",
            "{} does not answer. Check the internet connection, and that the firewall lets connections to port 443 of this address out.",
        ),
        Trouble::Filter => (
            "Между компютъра и {} има филтър, който подменя сертификата на сайта. Помолете администратора на мрежата да изключи този адрес от проверката.",
            "Between this computer and {} there is a filter that replaces the site's certificate. Ask the network's administrator to leave this address out of the inspection.",
        ),
        Trouble::WebSocket => (
            "{} отговаря, но връзката, която програмата ползва (WebSocket), не минава. Обикновено я спира филтър или прокси: разрешете този адрес.",
            "{} answers, but the connection the program uses (WebSocket) does not get through. Usually a filter or a proxy stops it: allow this address.",
        ),
        Trouble::Clock => (
            "Часовникът на компютъра изглежда грешен и сертификатът на {} не се приема. Сверете датата и часа.",
            "This computer's clock seems wrong, so the certificate of {} is not accepted. Set the date and time.",
        ),
        Trouble::Code => (
            "{} отговаря, но няма мрежа с този код. Кодът може да е сменен: изтеглете инсталатора отново от страницата на мрежата.",
            "{} answers, but no network has this code. It may have been replaced: download the installer again from the network's page.",
        ),
        Trouble::Removed => (
            "Този компютър е премахнат от мрежата в {}. Само администраторът ѝ може да го върне.",
            "This computer was removed from the network at {}. Only the network's administrator can let it back.",
        ),
        Trouble::Blocked => (
            "{} не приема този компютър, защото е връщал грешни резултати. Може паметта или процесорът му да са повредени.",
            "{} does not accept this computer because it returned wrong results. Its memory or processor may be faulty.",
        ),
        Trouble::Other => (
            "Връзката с {} не успя. Подробностите са на реда по-долу.",
            "The connection to {} failed. The details are on the line below.",
        ),
    };
    [bg.replacen("{}", host, 1), en.replacen("{}", host, 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_is_told_apart() {
        for (error, expected) in [
            (
                "connecting to wss://x: failed to lookup address information: nodename nor servname provided",
                Trouble::Name,
            ),
            (
                "IO error: No such host is known. (os error 11001)",
                Trouble::Name,
            ),
            (
                "IO error: Connection refused (os error 61)",
                Trouble::Address,
            ),
            (
                "A connection attempt failed (os error 10060)",
                Trouble::Address,
            ),
            (
                "IO error: invalid peer certificate: UnknownIssuer",
                Trouble::Filter,
            ),
            (
                "invalid peer certificate: certificate expired: verification time …",
                Trouble::Clock,
            ),
            (
                "invalid peer certificate: certificate not valid yet",
                Trouble::Clock,
            ),
            ("HTTP error: 403 Forbidden", Trouble::WebSocket),
            (
                "the coordinator refused: this network does not exist: the link may be out of date",
                Trouble::Code,
            ),
            (
                "the coordinator refused: this device was removed from the network",
                Trouble::Removed,
            ),
            (
                "the coordinator refused: this device is blocked: too many wrong results",
                Trouble::Blocked,
            ),
            ("something else", Trouble::Other),
        ] {
            assert_eq!(trouble(error), expected, "{error}");
        }
    }

    #[test]
    fn every_advice_names_the_address() {
        for t in [
            Trouble::Name,
            Trouble::Address,
            Trouble::Filter,
            Trouble::WebSocket,
            Trouble::Clock,
            Trouble::Code,
            Trouble::Removed,
            Trouble::Blocked,
            Trouble::Other,
        ] {
            for text in advice(t, "royak.example") {
                assert!(text.contains("royak.example") && !text.contains("{}"));
            }
        }
    }
}
