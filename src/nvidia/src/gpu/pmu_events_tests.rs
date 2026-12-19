extern crate std;
use super::*;
use std::{format, string::String, vec::Vec};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[2 * index..2 * index + 2], 16).unwrap())
        .collect()
}

#[test]
fn table_is_sorted_and_unique() {
    assert!(HANDLERS
        .windows(2)
        .all(|pair| (pair[0].unit, pair[0].kind) < (pair[1].unit, pair[1].kind)));
    assert_eq!(handler(3, 0).unwrap().function, 43072);
    assert_eq!(handler(DETACHED.0, DETACHED.1).unwrap().function, 21459);
    assert!(handler(0x0a, 0).is_none() && handler(3, 8).is_none());
    let mut reply = [0u8; 0x40];
    reply[5] = REPLY_UNIT;
    reply[6] = REPLY_TYPE;
    assert!(is_reply(&reply));
    reply[6] = 1;
    assert!(!is_reply(&reply));
}

/// Kind K of the service oracle: _nv052457rm executed for 432 pairs.
#[test]
#[ignore = "needs NV_RS_PMU_SERVICE_ORACLE"]
fn compare_original_event_table() {
    let path = std::env::var("NV_RS_PMU_SERVICE_ORACLE").unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let mut statistics = Statistics::default();
    let (mut rows, mut handled) = (0, 0);
    for line in text.lines().filter(|line| line.starts_with("K|")) {
        let fields: Vec<&str> = line.split('|').collect();
        let message = unhex(fields[1].split("msg=").nth(1).unwrap());
        let now = fields[4]
            .split(' ')
            .find_map(|token| token.strip_prefix("tm:"))
            .map(|value| u32::from_str_radix(value, 16).unwrap())
            .unwrap();
        statistics.record(now, &message);
        let selected = handler(message[5], message[6]);
        let name = selected.map_or(String::from("-"), |entry| format!("{:06}", entry.function));
        let expected = format!(
            "handler={name} stats={:x}:{:x}:{:x}:{:x}",
            statistics.count, statistics.total, statistics.shortest, statistics.longest
        );
        assert_eq!(fields[3], expected, "{}", fields[1]);
        assert_eq!(
            fields[2],
            format!("{:x}", result(selected, NvStatus::OK, &message)),
            "{}",
            fields[1]
        );
        assert_eq!(
            fields[4].contains(" h:") || fields[4].starts_with("h:"),
            selected.is_some()
        );
        rows += 1;
        handled += usize::from(selected.is_some());
    }
    assert_eq!((rows, handled), (432, HANDLERS.len()));
}
