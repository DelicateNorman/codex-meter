//! Strict adapters for public, standard-tier text pricing.

use std::{collections::BTreeMap, time::Duration};

use anyhow::{Context, Result, bail};
use regex::Regex;

use super::{Price, https_get};

pub struct FetchReport {
    pub entries: Vec<Price>,
    pub summary: String,
}

pub fn fetch(timeout: Duration, now: &str) -> FetchReport {
    let mut entries = Vec::new();
    let mut statuses = Vec::new();
    for (name, host, path, parser) in [
        (
            "OpenAI",
            "developers.openai.com",
            "/api/docs/pricing.md",
            parse_openai as fn(&str, &str) -> Result<Vec<Price>>,
        ),
        (
            "Grok",
            "docs.grok.com",
            "/developers/pricing.md",
            parse_grok,
        ),
        (
            "Gemini",
            "aistudio.google.com",
            "/docs/pricing",
            parse_gemini,
        ),
    ] {
        let result = https_get(host, path, timeout).and_then(|body| {
            let text = std::str::from_utf8(&body).context("response is not UTF-8")?;
            parser(text, now)
        });
        match result {
            Ok(prices) if !prices.is_empty() => {
                statuses.push(format!("{name}: {} models", prices.len()));
                entries.extend(prices);
            }
            Ok(_) => statuses.push(format!("{name}: no supported prices found")),
            Err(error) => statuses.push(format!("{name}: update failed ({error:#})")),
        }
    }
    let microsoft = https_get(
        "prices.azure.com",
        "/api/retail/prices?%24filter=productName%20eq%20%27MAI%20Models%27%20and%20armRegionName%20eq%20%27eastus%27%20and%20contains%28meterName%2C%20%27Code%27%29",
        timeout,
    )
    .and_then(|body| parse_microsoft(&body, now));
    match microsoft {
        Ok(prices) if !prices.is_empty() => {
            statuses.push(format!("Microsoft Foundry: {} models", prices.len()));
            entries.extend(prices);
        }
        Ok(_) => statuses.push("Microsoft Foundry: no supported MAI Code rates".into()),
        Err(error) => statuses.push(format!("Microsoft Foundry: update failed ({error:#})")),
    }
    FetchReport {
        entries,
        summary: statuses.join("; "),
    }
}

fn parse_microsoft(body: &[u8], now: &str) -> Result<Vec<Price>> {
    let value: serde_json::Value = serde_json::from_slice(body)?;
    if !value["NextPageLink"].is_null() {
        bail!("MAI pricing response is incomplete");
    }
    let items = value["Items"].as_array().context("missing retail prices")?;
    let current = chrono::DateTime::parse_from_rfc3339(now)?;
    let modern =
        Regex::new(r"^(MAI-Code-[0-9]+(?:\.[0-9]+)?(?:-Flash)?) (Inp|Cd Inp|Opt) glbl 1M Tokens$")?;
    let legacy =
        Regex::new(r"^Code ([0-9]+\.[0-9]+) Flash (Input|Cd Input|Output) [Gg]lbl 1M Tokens$")?;
    let mut models: BTreeMap<String, [Option<f64>; 3]> = BTreeMap::new();
    for item in items {
        if item["currencyCode"] != "USD"
            || item["productName"] != "MAI Models"
            || item["armRegionName"] != "eastus"
            || item["unitOfMeasure"] != "1M"
            || item["type"] != "Consumption"
            || item["tierMinimumUnits"].as_f64() != Some(0.0)
        {
            continue;
        }
        let Some(start) = item["effectiveStartDate"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        else {
            continue;
        };
        if start > current {
            continue;
        }
        let Some(name) = item["meterName"].as_str() else {
            continue;
        };
        let (model, kind) = if let Some(c) = modern.captures(name) {
            (c[1].to_ascii_lowercase(), c[2].to_owned())
        } else if let Some(c) = legacy.captures(name) {
            (format!("mai-code-{}-flash", &c[1]), c[2].to_owned())
        } else {
            continue;
        };
        let index = match kind.as_str() {
            "Inp" | "Input" => 0,
            "Cd Inp" | "Cd Input" => 1,
            "Opt" | "Output" => 2,
            _ => continue,
        };
        let Some(amount) = item["retailPrice"]
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0)
        else {
            continue;
        };
        if models.entry(model).or_default()[index]
            .replace(amount)
            .is_some()
        {
            bail!("ambiguous MAI pricing meters");
        }
    }
    Ok(models
        .into_iter()
        .filter_map(|(model, rates)| match rates {
            [Some(input), Some(cached), Some(output)] => {
                Some(price(&model, "microsoft", now, input, cached, output))
            }
            _ => None,
        })
        .collect())
}

fn price(model: &str, provider: &str, now: &str, input: f64, cached: f64, output: f64) -> Price {
    Price {
        model: model.into(),
        provider: provider.into(),
        effective_from: now.into(),
        version: format!("{provider}-observed-{now}"),
        input_per_million: input,
        cached_input_per_million: cached,
        cache_write_per_million: 0.0,
        cache_write_priced: false,
        output_per_million: output,
        long_context_threshold: None,
        long_context_input_multiplier: 1.0,
        long_context_output_multiplier: 1.0,
    }
}

pub fn same_rates(a: &Price, b: &Price) -> bool {
    a.input_per_million == b.input_per_million
        && a.cached_input_per_million == b.cached_input_per_million
        && a.cache_write_per_million == b.cache_write_per_million
        && a.cache_write_priced == b.cache_write_priced
        && a.output_per_million == b.output_per_million
        && a.long_context_threshold == b.long_context_threshold
        && a.long_context_input_multiplier == b.long_context_input_multiplier
        && a.long_context_output_multiplier == b.long_context_output_multiplier
}

fn dollars(value: &str) -> Option<f64> {
    let value = value.trim().strip_prefix('$')?.parse::<f64>().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value)
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn parse_openai(text: &str, now: &str) -> Result<Vec<Price>> {
    let standard = text
        .split_once("### Standard pricing data")
        .context("standard pricing section missing")?
        .1;
    let section = standard
        .split_once("### Fast pricing data")
        .context("end of standard pricing section missing")?
        .0;
    if !section.contains("| Model | Short context input | Short context output | Short context cached input | Short context 30m write | Short context 12h write | Long context input | Long context output | Long context cached input | Long context 30m write | Long context 12h write |") {
        bail!("standard pricing columns changed");
    }
    let mut prices = Vec::new();
    for line in section.lines().filter(|line| line.starts_with("| gpt-")) {
        let c = cells(line);
        let Some(model) = c.first().and_then(|name| name.split_whitespace().next()) else {
            continue;
        };
        if !model
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b))
        {
            continue;
        }
        if c.len() == 11 {
            let (
                Some(input),
                Some(output),
                Some(cached),
                Some(long_input),
                Some(long_output),
                Some(long_cached),
            ) = (
                dollars(c[1]),
                dollars(c[2]),
                dollars(c[3]),
                dollars(c[6]),
                dollars(c[7]),
                dollars(c[8]),
            )
            else {
                continue;
            };
            if input == 0.0
                || output == 0.0
                || cached == 0.0
                || (long_input / input - long_cached / cached).abs() > 0.000001
            {
                continue;
            }
            let mut item = price(model, "openai", now, input, cached, output);
            item.long_context_threshold = Some(272_000);
            item.long_context_input_multiplier = long_input / input;
            item.long_context_output_multiplier = long_output / output;
            if let (Some(write), Some(long_write)) = (dollars(c[4]), dollars(c[9])) {
                if write > 0.0 && (long_write / write - long_input / input).abs() < 0.000001 {
                    item.cache_write_per_million = write;
                    item.cache_write_priced = true;
                }
            }
            prices.push(item);
        } else if c.len() == 4 {
            if let (Some(input), Some(output), Some(cached)) =
                (dollars(c[1]), dollars(c[2]), dollars(c[3]))
            {
                prices.push(price(model, "openai", now, input, cached, output));
            }
        }
    }
    Ok(prices)
}

fn parse_grok(text: &str, now: &str) -> Result<Vec<Price>> {
    let text_prices = text
        .split_once("### Text API Pricing")
        .context("text pricing section missing")?
        .1;
    let section = text_prices
        .split_once("### Image")
        .context("end of text pricing section missing")?
        .0;
    if !section.contains(
        "| Model | Context | Input / 1M tokens | Cached input / 1M tokens | Output / 1M tokens |",
    ) {
        bail!("text pricing columns changed");
    }
    let mut prices = Vec::new();
    for line in section.lines().filter(|line| line.starts_with("| grok-")) {
        let c = cells(line);
        if c.len() != 5 || !c[0].ends_with("(< 200k prompt tokens)") {
            continue;
        }
        let model = c[0].split_whitespace().next().unwrap_or_default();
        let (Some(input), Some(cached), Some(output)) =
            (dollars(c[2]), dollars(c[3]), dollars(c[4]))
        else {
            continue;
        };
        let long = section
            .lines()
            .map(cells)
            .find(|row| row.len() == 5 && row[0] == format!("{model} (≥ 200k prompt tokens)"));
        let Some(long) = long else { continue };
        let (Some(long_input), Some(long_cached), Some(long_output)) =
            (dollars(long[2]), dollars(long[3]), dollars(long[4]))
        else {
            continue;
        };
        if input == 0.0
            || cached == 0.0
            || output == 0.0
            || (long_input / input - long_cached / cached).abs() > 0.000001
        {
            continue;
        }
        let mut item = price(model, "xai", now, input, cached, output);
        item.long_context_threshold = Some(199_999);
        item.long_context_input_multiplier = long_input / input;
        item.long_context_output_multiplier = long_output / output;
        prices.push(item);
    }
    Ok(prices)
}

fn parse_gemini(text: &str, now: &str) -> Result<Vec<Price>> {
    let heading = Regex::new(r#"(?m)^## [^\n]*\{% id="(gemini-[a-z0-9.-]+)" %\}"#)?;
    let mut prices = Vec::new();
    let headings: Vec<_> = heading.captures_iter(text).collect();
    for (index, capture) in headings.iter().enumerate() {
        let model = &capture[1];
        let start = capture.get(0).context("missing model heading")?.end();
        let end = headings
            .get(index + 1)
            .and_then(|next| next.get(0))
            .map_or(text.len(), |next| next.start());
        let section = &text[start..end];
        let Some(standard) = section
            .split("{% tab title=\"Standard\" %}")
            .nth(1)
            .and_then(|part| part.split("{% /tab %}").next())
        else {
            continue;
        };
        if !standard.contains("* Paid Tier, per 1M tokens in USD") {
            continue;
        }
        let mut input = None;
        let mut output = None;
        let mut cached = None;
        for field in standard.split("---") {
            let items: Vec<_> = field
                .lines()
                .filter_map(|line| line.trim().strip_prefix("* "))
                .collect();
            if items.len() != 3 {
                continue;
            }
            let value = dollars(items[2].trim());
            if items[0] == "Input price" {
                input = value;
            } else if items[0].starts_with("Output price") {
                output = value;
            } else if items[0] == "Context caching price" {
                cached = value;
            }
        }
        if let (Some(input), Some(cached), Some(output)) = (input, cached, output) {
            prices.push(price(model, "google", now, input, cached, output));
        }
    }
    Ok(prices)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-12T00:00:00Z";

    #[test]
    fn reads_standard_openai_and_grok_rates_without_fast_tier() {
        let openai = "### Standard pricing data\n| Model | Short context input | Short context output | Short context cached input | Short context 30m write | Short context 12h write | Long context input | Long context output | Long context cached input | Long context 30m write | Long context 12h write |\n| gpt-6-sol | $2 | $10 | $0.2 | $2.5 | $5 | $4 | $15 | $0.4 | $5 | $10 |\n### Fast pricing data\n| gpt-6-sol | $4 | $20 | $0.4 |\n";
        let prices = parse_openai(openai, NOW).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].output_per_million, 10.0);
        assert_eq!(prices[0].long_context_threshold, Some(272_000));
        assert!(prices[0].cache_write_priced);
        let grok = "### Text API Pricing\n| Model | Context | Input / 1M tokens | Cached input / 1M tokens | Output / 1M tokens |\n| grok-4.7 (< 200k prompt tokens) | 500k | $2 | $0.5 | $6 |\n| grok-4.7 (≥ 200k prompt tokens) | 500k | $4 | $1 | $12 |\n### Image";
        let prices = parse_grok(grok, NOW).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].long_context_threshold, Some(199_999));
        assert!(!prices[0].cache_write_priced);
    }

    #[test]
    fn reads_only_unambiguous_standard_gemini_prices() {
        let text = "## Gemini 4 {% id=\"gemini-4-neon\" %}\n{% tab title=\"Standard\" %}\n* Paid Tier, per 1M tokens in USD\n---\n* Input price\n* Not available\n* $3.00\n---\n* Output price (including thinking tokens)\n* Not available\n* $15.00\n---\n* Context caching price\n* Not available\n* $0.15\n{% /tab %}\n{% tab title=\"Batch\" %}\n";
        let prices = parse_gemini(text, NOW).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].input_per_million, 3.0);
        assert_eq!(prices[0].cached_input_per_million, 0.15);
        assert!(
            parse_gemini(&text.replace("$3.00", "$3.00 (text)"), NOW)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn reads_complete_global_foundry_meters_without_guessing_missing_prices() {
        let meter = |name, amount| {
            serde_json::json!({
                "currencyCode": "USD", "productName": "MAI Models", "armRegionName": "eastus",
                "unitOfMeasure": "1M", "type": "Consumption", "tierMinimumUnits": 0.0,
                "effectiveStartDate": "2026-11-01T00:00:00Z", "meterName": name,
                "retailPrice": amount
            })
        };
        let mut items = vec![
            meter("MAI-Code-2-Flash Inp glbl 1M Tokens", 0.05),
            meter("MAI-Code-2-Flash Cd Inp glbl 1M Tokens", 0.005),
            meter("MAI-Code-2-Flash Opt glbl 1M Tokens", 0.25),
            meter("MAI-Code-2 Inp glbl 1M Tokens", 0.5),
        ];
        let payload = |items: &[serde_json::Value]| {
            serde_json::to_vec(&serde_json::json!({"Items": items, "NextPageLink": null})).unwrap()
        };
        let prices = parse_microsoft(&payload(&items), NOW).unwrap();
        assert_eq!(prices.len(), 1);
        assert_eq!(prices[0].model, "mai-code-2-flash");
        assert_eq!(prices[0].cached_input_per_million, 0.005);
        items.push(items[0].clone());
        assert!(parse_microsoft(&payload(&items), NOW).is_err());
    }
}
