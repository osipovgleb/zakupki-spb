use super::{
    InvalidInput, Site,
    parse::{self, Page, Query, Row, SITE, digits, kopecks, money, stamp},
    sourced, validate_text,
};
use anyhow::{Context, Result, ensure};
use chrono::{NaiveDate, NaiveDateTime, TimeDelta, Utc};
use common::{Direction, Filters, Order, Pick, Scope, Search, Sort};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

fn document(filters: &Filters) -> Result<Query> {
    let mut q = Query::new();
    if let Some(inn) = &filters.inn {
        ensure!(
            digits(inn) && inn.len() == 10,
            "ИНН заказчика должен состоять из 10 цифр"
        );
        q.insert("inn".into(), inn.clone());
    }
    if let Some(law) = filters.law {
        ensure!(matches!(law, 44 | 223), "Допустимы 44 и 223");
        q.insert(
            "federalLaw".into(),
            if law == 44 { "1" } else { "2" }.into(),
        );
    }
    let min = filters
        .min
        .as_deref()
        .map(kopecks)
        .transpose()?
        .unwrap_or(0);
    if min > 0 {
        q.insert(
            "max_sum-from".into(),
            money(filters.min.as_deref().unwrap_or(""))?,
        );
    }
    if let Some(s) = filters.max.as_deref() {
        let max = kopecks(s)?;
        ensure!(max > 0 && max >= min, "Неверный диапазон цен");
        q.insert("max_sum-to".into(), money(s)?);
    }
    for (field, lower, upper) in [
        (
            "publication_date_time",
            &filters.published_from,
            &filters.published_to,
        ),
        (
            "offer_date_end",
            &filters.deadline_from,
            &filters.deadline_to,
        ),
    ] {
        let mut earliest = NaiveDate::MIN;
        for (side, date) in [("from", lower), ("to", upper)] {
            if let Some(v) = date {
                let d = NaiveDate::parse_from_str(v, "%d.%m.%Y")
                    .context("Ожидается дата ДД.ММ.ГГГГ")?;
                ensure!(d >= earliest, "Обратный диапазон дат");
                earliest = d;
                q.insert(format!("{field}-{side}"), d.format("%d.%m.%Y").to_string());
            }
        }
    }
    Ok(q)
}
fn category(id: &str) -> Result<String> {
    ensure!(
        digits(id.strip_prefix('c').unwrap_or(id)) && id.len() <= 20,
        "Нужен ID категории"
    );
    Ok(format!("category[{id}]"))
}
fn parameters(s: &Search) -> Result<Query> {
    let mut q = document(&s.filters)?;
    let status = s.status.as_deref().unwrap_or("3");
    ensure!(
        matches!(
            status,
            "3" | "103" | "11" | "43" | "63" | "46" | "45" | "12" | "all"
        ),
        "Неизвестный статус"
    );
    if status != "all" {
        q.insert("status_id".into(), status.to_owned());
    }
    for (field, v) in [
        ("keywords", &s.keywords),
        ("positionName", &s.item),
        ("reestrNumber", &s.number),
    ] {
        if let Some(v) = v {
            validate_text(v)?;
            q.insert(field.into(), v.clone());
        }
    }
    if let Some(v) = &s.number {
        ensure!(digits(v) && v.len() <= 14, "Неверный реестровый номер");
    }
    ensure!(s.categories.len() <= 10, "Слишком много категорий");
    for id in &s.categories {
        q.insert(category(id)?, id.clone());
    }
    let limit = s.limit.unwrap_or(50);
    let page = s.page.unwrap_or(1);
    ensure!(
        matches!(limit, 10 | 25 | 50) && (1..=1_000_000).contains(&page),
        "Проверьте limit и page"
    );
    q.insert("page".into(), page.to_string());
    q.insert("limit".into(), limit.to_string());
    q.insert(
        "dir".into(),
        match s.dir {
            Direction::Asc => "asc",
            Direction::Desc => "desc",
        }
        .into(),
    );
    q.insert(
        "order".into(),
        match s.order {
            Order::PublicationDateTime => "publication_date_time",
            Order::MaxSum => "max_sum",
            Order::OfferDateEnd => "offer_date_end",
        }
        .into(),
    );
    Ok(q)
}
fn queries(p: &Pick) -> Result<Vec<Query>> {
    ensure!(
        p.terms.len() <= 10 && p.categories.len() <= 10 && p.exclude.len() <= 40,
        "Слишком много условий"
    );
    ensure!(
        (1..=50).contains(&p.pages.unwrap_or(10)) && (1..=100).contains(&p.top.unwrap_or(20)),
        "pages 1..50, top 1..100"
    );
    let mut qs = vec![];
    for term in &p.terms {
        validate_text(term)?;
        let fields: &[&str] = match p.scope {
            Scope::Both => &["keywords", "positionName"],
            Scope::Keywords => &["keywords"],
            Scope::Item => &["positionName"],
        };
        for key in fields {
            qs.push(Query::from([((*key).into(), term.trim().to_owned())]));
        }
    }
    for id in &p.categories {
        qs.push(Query::from([(category(id)?, id.clone())]));
    }
    for term in &p.exclude {
        validate_text(term)?
    }
    if qs.is_empty() {
        qs.push(Query::new())
    }
    let mut seen = HashSet::new();
    qs.retain(|q| seen.insert(q.clone()));
    Ok(qs)
}
fn count_ok(row: &Row, max: Option<u32>) -> bool {
    max.is_none_or(|m| row.offer_count.is_some_and(|n| n <= m))
}
fn shortlist(rows: HashMap<String, Row>, p: &Pick, now: NaiveDateTime) -> Vec<Row> {
    let exclude = p
        .exclude
        .iter()
        .map(|x| x.to_lowercase())
        .collect::<Vec<_>>();
    let mut out: Vec<Row> = rows
        .into_values()
        .filter(|r| {
            r.status == "Подача оферт"
                && r.deadline > now
                && (r.deadline - now).num_seconds() >= i64::from(p.min_hours) * 3600
                && count_ok(r, p.filters.max_offers)
                && !exclude.iter().any(|x| r.title.to_lowercase().contains(x))
        })
        .collect();
    out.sort_by(|a, b| {
        let ord = match p.sort {
            Sort::Competition => (a.offer_count.is_none(), a.offer_count, a.deadline).cmp(&(
                b.offer_count.is_none(),
                b.offer_count,
                b.deadline,
            )),
            Sort::Deadline => a.deadline.cmp(&b.deadline),
            Sort::Price => b.price.cmp(&a.price),
            Sort::Newest => b.published.cmp(&a.published),
        };
        ord.then_with(|| a.id.cmp(&b.id))
    });
    out
}

impl Site {
    async fn page(&self, q: &Query) -> Result<(String, Page)> {
        let (url, body) = self.get("catalog/procedure/index/", q).await?;
        Ok((url, parse::list(&body, q)?))
    }
    pub async fn search(&self, s: Search) -> Result<Value> {
        let q = parameters(&s).map_err(InvalidInput::from)?;
        let (url, mut page) = self.page(&q).await?;
        page.rows.retain(|r| count_ok(r, s.filters.max_offers));
        page.matched_on_page = page.rows.len();
        let mut v = serde_json::to_value(page)?;
        v["max_offers"] = json!(s.filters.max_offers);
        Ok(sourced(v, url))
    }
    pub async fn pick(&self, p: Pick) -> Result<Value> {
        let base = parameters(&Search {
            filters: p.filters.clone(),
            ..Default::default()
        })
        .map_err(InvalidInput::from)?;
        let queries = queries(&p).map_err(InvalidInput::from)?;
        let mut unique = HashMap::<String, Row>::new();
        let mut scans = vec![];
        let mut requests = 0;
        let mut complete = true;
        for query in queries {
            let mut q = base.clone();
            q.extend(query.clone());
            let mut next = Some(1u32);
            let mut total = None;
            let mut read = 0;
            while let Some(page) = next {
                if read >= p.pages.unwrap_or(10) || requests >= 40 {
                    complete = false;
                    break;
                }
                q.insert("page".into(), page.to_string());
                let (_, resp) = self.page(&q).await?;
                requests += 1;
                read += 1;
                next = resp.next_page;
                total = Some(resp.total_on_site);
                for mut r in resp.rows {
                    if let Some(old) = unique.remove(&r.id) {
                        r.matched_by = old.matched_by
                    }
                    if !query.is_empty() && !r.matched_by.contains(&query) {
                        r.matched_by.push(query.clone());
                    }
                    unique.insert(r.id.clone(), r);
                }
            }
            scans.push(
                json!({"query":query,"total_on_site":total,"pages_read":read,"next_page":next}),
            );
        }
        let now = Utc::now().naive_utc() + TimeDelta::hours(3);
        let seen = unique.len();
        let mut rows = shortlist(unique, &p, now);
        let matched = rows.len();
        rows.truncate(p.top.unwrap_or(20));
        Ok(sourced(
            json!({"checked_msk":stamp(&now),"criteria":p,"scans":scans,"all_pages_read":complete,
            "unique_seen":seen,"matched":matched,"shown":rows.len(),"rows":rows}),
            format!("{SITE}/catalog/procedure/"),
        ))
    }
}
pub async fn validate(p: Pick) -> Result<Value> {
    queries(&p).map_err(InvalidInput::from)?;
    document(&p.filters).map_err(InvalidInput::from)?;
    Ok(json!({"ok":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_filters() {
        let s: Search = serde_json::from_value(
            json!({"filters":{"min":"8000","deadline_from":"12.02.2026","inn":"7802942961"}}),
        )
        .unwrap();
        let params = parameters(&s).unwrap();
        assert_eq!(params["max_sum-from"], "8000.00");
        assert_eq!(params["offer_date_end-from"], "12.02.2026");
        assert_eq!(params["status_id"], "3");
        assert!(category("x&url=").is_err());
    }
    #[test]
    fn queries_are_unique() {
        let p: Pick =
            serde_json::from_value(json!({"terms":["usb","usb"],"categories":["c13"]})).unwrap();
        assert_eq!(queries(&p).unwrap().len(), 3);
        assert!(serde_json::from_value::<Pick>(json!({"unexpected":true})).is_err());
    }
}
