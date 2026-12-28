//! Referensi tren pencarian Google (RSS publik "Daily Search Trends").
//! Tidak butuh API key. Dipakai sebagai sinyal permintaan, bukan data penjualan.

use anyhow::Result;

/// Mengembalikan (keyword, perkiraan traffic) dari feed Google Trends untuk negara `geo`.
pub async fn fetch(geo: &str) -> Result<Vec<(String, i64)>> {
    let url = format!("https://trends.google.com/trending/rss?geo={geo}");
    let xml = reqwest::Client::new()
        .get(url)
        .header("user-agent", "Mozilla/5.0 (compatible; TrendReader/0.1)")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse(&xml))
}

fn tag<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let s = block.find(&open)? + open.len();
    let e = block[s..].find(&close)? + s;
    Some(block[s..e].trim())
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
}

/// "200+" -> 200, "2K+" -> 2000, "1M+" -> 1_000_000
fn parse_traffic(s: &str) -> i64 {
    let t = s.trim().trim_end_matches('+').replace(',', "");
    let (num, mult) = match t.chars().last() {
        Some('K') | Some('k') => (&t[..t.len() - 1], 1_000.0),
        Some('M') | Some('m') => (&t[..t.len() - 1], 1_000_000.0),
        _ => (t.as_str(), 1.0),
    };
    (num.parse::<f64>().unwrap_or(0.0) * mult) as i64
}

fn parse(xml: &str) -> Vec<(String, i64)> {
    xml.split("<item>")
        .skip(1)
        .filter_map(|item| {
            let title = unescape(tag(item, "title")?);
            let traffic = tag(item, "ht:approx_traffic").map(parse_traffic).unwrap_or(0);
            Some((title, traffic))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_traffic_suffixes() {
        assert_eq!(parse_traffic("200+"), 200);
        assert_eq!(parse_traffic("2K+"), 2000);
        assert_eq!(parse_traffic("1M+"), 1_000_000);
    }

    #[test]
    fn parses_items() {
        let xml = "<rss><channel><title>x</title><item><title>a &amp; b</title><ht:approx_traffic>5K+</ht:approx_traffic></item></channel></rss>";
        assert_eq!(parse(xml), vec![("a & b".to_string(), 5000)]);
    }
}
