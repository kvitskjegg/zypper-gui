// Sort the complete cached result set before taking the visible page.
use std::cmp::Ordering;

// RPM compares numeric and alphabetic segments separately; '~' sorts before
// the base version and '^' after the base but before its next segment.
fn segment_cmp(mut a: &[u8], mut b: &[u8]) -> Ordering {
    loop {
        while a.first().is_some_and(|c| !c.is_ascii_alphanumeric() && !matches!(*c, b'~' | b'^')) { a = &a[1..]; }
        while b.first().is_some_and(|c| !c.is_ascii_alphanumeric() && !matches!(*c, b'~' | b'^')) { b = &b[1..]; }
        match (a.first(), b.first()) {
            (Some(b'~'), Some(b'~')) => { a = &a[1..]; b = &b[1..]; continue; }
            (Some(b'~'), _) => return Ordering::Less,
            (_, Some(b'~')) => return Ordering::Greater,
            (Some(b'^'), Some(b'^')) => { a = &a[1..]; b = &b[1..]; continue; }
            (None, Some(b'^')) => return Ordering::Less,
            (Some(b'^'), None) => return Ordering::Greater,
            (Some(b'^'), _) => return Ordering::Less,
            (_, Some(b'^')) => return Ordering::Greater,
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            _ => {}
        }
        let numeric = a[0].is_ascii_digit();
        if numeric != b[0].is_ascii_digit() {
            return if numeric { Ordering::Greater } else { Ordering::Less };
        }
        let end = |s: &[u8]| s.iter().take_while(|c| if numeric { c.is_ascii_digit() } else { c.is_ascii_alphabetic() }).count();
        let (i, j) = (end(a), end(b));
        let (mut x, mut y) = (&a[..i], &b[..j]);
        if numeric {
            x = &x[x.iter().take_while(|c| **c == b'0').count()..];
            y = &y[y.iter().take_while(|c| **c == b'0').count()..];
            let order = x.len().cmp(&y.len());
            if order != Ordering::Equal { return order; }
        }
        let order = x.cmp(y);
        if order != Ordering::Equal { return order; }
        a = &a[i..]; b = &b[j..];
    }
}

pub fn evr_cmp(a: &str, b: &str) -> Ordering {
    fn split(s: &str) -> (&str, &str, &str) {
        let (epoch, rest) = s.split_once(':').unwrap_or(("0", s));
        let (version, release) = rest.split_once('-').unwrap_or((rest, ""));
        (epoch, version, release)
    }
    let (ae, av, ar) = split(a);
    let (be, bv, br) = split(b);
    segment_cmp(ae.as_bytes(), be.as_bytes())
        .then_with(|| segment_cmp(av.as_bytes(), bv.as_bytes()))
        .then_with(|| segment_cmp(ar.as_bytes(), br.as_bytes()))
}

pub fn sort(rows: &mut [[String; 5]], column: i32, descending: bool) {
    let column = usize::try_from(column).ok().filter(|i| *i < 5).unwrap_or(0);
    // Keep equivalent keys stable. Use ASCII-insensitive display ordering for
    // names/repositories, without allocating lowercase strings per comparison.
    rows.sort_by(|a, b| {
        let order = if column == 1 { evr_cmp(&a[1], &b[1]) } else {
            a[column].bytes().map(|c| c.to_ascii_lowercase())
                .cmp(b[column].bytes().map(|c| c.to_ascii_lowercase()))
        };
        if descending { order.reverse() } else { order }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rpm_versions() {
        for (a,b) in [("1.0-1","2.0.0~beta.1-2.1"), ("1.9","1.10"), ("1.0~rc1","1.0"), ("1.0","1.0^git"), ("1.0^git","1.0.1"), ("9.9","1:1.0"), ("1.0-2","1.0-10")] {
            assert_eq!(evr_cmp(a,b), Ordering::Less, "{a} vs {b}");
            assert_eq!(evr_cmp(b,a), Ordering::Greater);
        }
        assert_eq!(evr_cmp("0:1.01-1","1.1-1"), Ordering::Equal);
    }
    #[test]
    fn sort_before_pagination() {
        let mut rows: Vec<_> = (0..1000).rev().map(|i| [format!("pkg{i:04}"), "1".into(), "x86_64".into(), "repo".into(), "installed".into()]).collect();
        sort(&mut rows, 0, false);
        assert_eq!(rows[0][0], "pkg0000");
        assert_eq!(rows[499][0], "pkg0499");
        sort(&mut rows, 0, true);
        assert_eq!(rows[0][0], "pkg0999");
        assert_eq!(rows[500][0], "pkg0499");
    }
    #[test]
    fn other_columns() {
        let mut rows = [["a","1.10","x86_64","A","installed"].map(str::to_owned), ["b","1.9","noarch","Z","not-installed"].map(str::to_owned)];
        sort(&mut rows, 1, false); assert_eq!(rows[0][0], "b");
        sort(&mut rows, 2, true); assert_eq!(rows[0][0], "a");
        sort(&mut rows, 3, true); assert_eq!(rows[0][0], "b");
        sort(&mut rows, 4, false); assert_eq!(rows[0][0], "a");
    }
}
