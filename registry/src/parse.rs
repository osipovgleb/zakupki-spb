//! The only module aware of the public site's HTML structure.
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDateTime;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub const SITE: &str = "http://estore.gz-spb.ru/electronicshop";
pub type Query = BTreeMap<String, String>;

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("constant CSS selector")
}
fn text(el: ElementRef<'_>) -> String {
    el.text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}
fn cell(row: ElementRef<'_>, css: &str) -> Result<String> {
    Ok(text(
        row.select(&selector(css))
            .next()
            .with_context(|| format!("Нет ячейки {css}"))?,
    ))
}

pub fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|x| x.is_ascii_digit())
}

pub fn kopecks(s: &str) -> Result<u64> {
    let s = s.split_whitespace().collect::<String>().replace(',', ".");
    let (rub, kop) = s.split_once('.').unwrap_or((&s, "00"));
    ensure!(
        digits(rub) && rub.len() <= 15 && digits(kop) && kop.len() <= 2,
        "Неверная сумма"
    );
    Ok(rub.parse::<u64>()? * 100 + kop.parse::<u64>()? * if kop.len() == 1 { 10 } else { 1 })
}
pub fn money(s: &str) -> Result<String> {
    let n = kopecks(s)?;
    Ok(format!("{}.{:02}", n / 100, n % 100))
}
fn date(s: &str) -> Result<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%H:%M %d.%m.%Y")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%d.%m.%Y %H:%M"))
        .context("Неизвестный формат даты реестра")
}
pub fn stamp(t: &NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M").to_string()
}
fn write_time<S: serde::Serializer>(v: &NaiveDateTime, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&stamp(v))
}
fn number(v: &Value) -> Result<u32> {
    if let Some(s) = v.as_str() {
        Ok(s.parse()?)
    } else {
        Ok(v.as_u64().context("Нет счётчика")?.try_into()?)
    }
}

#[derive(Serialize, Debug)]
pub struct Row {
    pub id: String,
    number: String,
    pub title: String,
    customer: String,
    #[serde(serialize_with = "write_time")]
    pub published: NaiveDateTime,
    #[serde(serialize_with = "write_time")]
    pub deadline: NaiveDateTime,
    max_sum: String,
    #[serde(skip)]
    pub price: u64,
    pub status: String,
    pub offer_count: Option<u32>,
    detail_url: String,
    offers_url: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub matched_by: Vec<Query>,
}
#[derive(Serialize, Debug)]
pub struct Page {
    pub total_on_site: u32,
    pub page: u32,
    pub page_size: u32,
    pub next_page: Option<u32>,
    pub rows_on_page: usize,
    pub matched_on_page: usize,
    pub rows: Vec<Row>,
}

pub fn list(html: &str, params: &Query) -> Result<Page> {
    let meta: Value = serde_json::from_str(
        html.split_once("MteGrid.gridData.Procedure = ")
            .context("Не найден реестр закупок")?
            .1
            .split_once(';')
            .context("Нет метаданных")?
            .0,
    )?;
    let page = number(&meta["currentPage"])?;
    let total = number(&meta["totalCount"])?;
    let size: u32 = params.get("limit").context("limit")?.parse()?;
    ensure!(
        page > 0 && Some(&page.to_string()) == params.get("page"),
        "Неверный номер страницы"
    );
    let doc = Html::parse_document(html);
    let markers: Vec<_> = doc
        .select(&selector("#designated-filters li"))
        .filter_map(|e| e.attr("id"))
        .collect();
    for (k, v) in params {
        if matches!(k.as_str(), "limit" | "page" | "dir" | "order") {
            continue;
        }
        if k.starts_with("category[") {
            ensure!(
                doc.select(&selector("input[hiddenattribute]"))
                    .any(|e| e.attr("hiddenattribute") == Some(v)),
                "Сайт не применил категорию {v}"
            );
        } else {
            let key = format!("designated-{}", k.split('-').next().unwrap_or(k));
            ensure!(
                markers.iter().any(|s| *s == key),
                "Сайт не подтвердил фильтр {k}"
            );
        }
    }
    let mut rows = Vec::new();
    for tr in doc.select(&selector("#Procedure tr[id^='rowId-']")) {
        let id = tr
            .attr("id")
            .and_then(|v| v.strip_prefix("rowId-"))
            .filter(|v| digits(v))
            .context("Неверный ID строки")?
            .to_owned();
        let actions = cell(tr, ".row-actions").unwrap_or_default();
        let count = actions
            .split_once("Просмотр оферт (")
            .and_then(|(_, s)| s.split_once(')'))
            .and_then(|(n, _)| n.parse().ok());
        let max_sum = money(&cell(tr, ".row-max_sum")?)?;
        let price = kopecks(&max_sum)?;
        if let Some(min) = params.get("max_sum-from") {
            ensure!(price >= kopecks(min)?, "Цена ниже фильтра")
        }
        if let Some(max) = params.get("max_sum-to") {
            ensure!(price <= kopecks(max)?, "Цена выше фильтра")
        }
        rows.push(Row {
            detail_url: format!("{SITE}/procedure/form/view/{id}/"),
            offers_url: count.map(|_| format!("{SITE}/procedure/{id}/search?withNds=1&view=true")),
            id,
            number: cell(tr, ".row-reestr_number")?,
            title: cell(tr, ".row-name")?,
            customer: cell(tr, ".row-customer")?,
            published: date(&cell(tr, ".row-publication_date_time")?)?,
            deadline: date(&cell(tr, ".row-offer_date_end")?)?,
            price,
            max_sum,
            status: cell(tr, ".row-status")?,
            offer_count: count,
            matched_by: Vec::new(),
        });
    }
    let expected = total
        .saturating_sub((page - 1).saturating_mul(size))
        .min(size);
    ensure!(rows.len() == expected as usize, "Неполная страница реестра");
    Ok(Page {
        total_on_site: total,
        page,
        page_size: size,
        next_page: (page.saturating_mul(size) < total).then(|| page + 1),
        rows_on_page: rows.len(),
        matched_on_page: rows.len(),
        rows,
    })
}

pub fn detail(html: &str) -> Result<Value> {
    let doc = Html::parse_document(html);
    let mut purchase = HashMap::new();
    for input in doc.select(&selector("input[name]")) {
        if let Some(key) = input
            .attr("name")
            .and_then(|s| s.strip_prefix("procedure[purchase]["))
            .and_then(|s| s.strip_suffix(']'))
        {
            purchase.insert(key, input.attr("value").unwrap_or_default());
        }
    }
    let read = |k: &str| {
        purchase
            .get(k)
            .copied()
            .with_context(|| format!("Не найдено поле {k}"))
    };
    let headers: Vec<_> = doc
        .select(&selector("#items th"))
        .map(|h| h.attr("class").unwrap_or(""))
        .collect();
    let mut items = Vec::new();
    for tr in doc.select(&selector("#items tr.lotItem")) {
        let mut data = HashMap::new();
        for input in tr.select(&selector("input[name]")) {
            let Some(name) = input
                .attr("name")
                .and_then(|s| s.strip_prefix("procedure[lotItems][items]["))
            else {
                continue;
            };
            if let Some((_, field)) = name.split_once("][") {
                let key = field
                    .strip_suffix("[value]")
                    .unwrap_or(field)
                    .trim_end_matches(']');
                data.insert(key, input.attr("value").unwrap_or_default());
            }
        }
        let required = |k: &str| {
            data.get(k)
                .copied()
                .with_context(|| format!("Отсутствует поле позиции {k}"))
        };
        let mut characteristics = vec![];
        let mut restrictions = vec![];
        let visible = tr
            .select(&selector("td"))
            .filter(|e| {
                !e.attr("style")
                    .unwrap_or_default()
                    .replace(' ', "")
                    .contains("display:none")
            })
            .collect::<Vec<_>>();
        for (name, td) in headers.iter().zip(visible) {
            let dest = match *name {
                "categoryCharacteristicsV2" => &mut characteristics,
                "restrictionsText" => &mut restrictions,
                _ => continue,
            };
            dest.extend(td.text().map(str::trim).filter(|s| !s.is_empty()));
        }
        items.push(json!({"name":required("name")?.trim(),"quantity":required("amount")?,"unit":required("okeiLocal")?,
            "unit_price":money(required("price")?)?,"sum":money(required("priceTotal")?)?,
            "okpd2":data.get("okpd2"),"kkn":data.get("categoryCodeV2"),"ktru":data.get("ktruCode"),
            "characteristics":characteristics,"restrictions":restrictions}));
    }
    ensure!(
        !items.is_empty() && digits(read("reestrNumber")?),
        "Карточка или позиции не найдены"
    );
    let mut files = vec![];
    for a in doc.select(&selector("#documents a[href]")) {
        if let Some(id) = a
            .attr("href")
            .and_then(|s| {
                s.strip_prefix("/electronicshop/procedures/file/download/procedure-document/")
            })
            .map(|s| s.trim_end_matches('/'))
            .filter(|s| digits(s))
        {
            files.push(json!({"name":text(a),"url":format!("{SITE}/procedures/file/download/procedure-document/{id}")}));
        }
    }
    Ok(
        json!({"number":read("reestrNumber")?,"title":read("procedureLotSubject")?,"status":read("status")?,
        "max_sum":money(read("procedureTotalPrice")?)?,"deadline":stamp(&date(read("offerDateEnd")?)?),
        "delivery_place":purchase.get("supplyPlace"),"delivery_period":purchase.get("supplyPeriod"),
        "description":purchase.get("procedureLotDescription"),"items":items,"files":files}),
    )
}

pub fn offers(html: &str) -> Result<Value> {
    ensure!(
        html.contains("MteGrid.gridData.procedureOfferSearchCatalog"),
        "Нет таблицы оферт"
    );
    let doc = Html::parse_document(html);
    let mut offers = Vec::new();
    let mut items = Vec::new();
    let mut submitted = None;
    let mut best = None::<(u64, String)>;
    let footer = selector("span.fullPriceNoPublic");
    for tr in doc.select(&selector("#procedureOfferSearchCatalog tbody tr")) {
        if tr.select(&selector(".row-lotItem")).next().is_some() {
            if items.is_empty() {
                submitted = Some(stamp(&date(&cell(tr, ".row-offerCreateDate")?)?))
            }
            items.push(json!({
                "item":cell(tr,".row-lotItem")?,"product":cell(tr,".row-positionName")?,
                "quantity":cell(tr,".row-remaining")?,
                "sum_with_vat":money(&cell(tr,".row-priceNdsQuantity")?)?,
                "sum_without_vat":money(&cell(tr,".row-priceQuantity")?)?,
                "max_sum":money(&cell(tr,".row-lotItemSum")?)?
            }));
        }
        if let Some(span) = tr.select(&footer).next() {
            ensure!(!items.is_empty(), "Итог без позиций");
            let price = money(span.attr("data-price").context("Нет итоговой суммы")?)?;
            let max = money(span.attr("data-max-price").context("Нет начальной цены")?)?;
            let amount = kopecks(&price)?;
            if best.as_ref().is_none_or(|(v, _)| amount < *v) {
                best = Some((amount, price.clone()))
            }
            offers.push(json!({"price":price,"max_sum":max,"submitted":submitted.take(),"items":std::mem::take(&mut items)}));
        }
    }
    ensure!(
        items.is_empty()
            && (!offers.is_empty()
                || doc
                    .select(&selector(".mte-grid-notfound"))
                    .any(|e| text(e).contains("Поданные оферты отсутствуют"))),
        "Не удалось подтвердить итоги оферт"
    );
    Ok(json!({"offers_on_page":offers.len(),"lowest_on_page":best.map(|x|x.1),"offers":offers}))
}

pub fn categories(body: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(body)?;
    let mut nodes: Vec<_> = v["data"]
        .as_array()
        .context("Нет данных справочника")?
        .iter()
        .rev()
        .collect();
    let mut result = vec![];
    while let Some(n) = nodes.pop() {
        let obj = &n["object"];
        if obj["hasCategory"] == 1 || obj["isCategory"] == 1 || obj["hasChildren"] != 1 {
            let id = match &obj["id"] {
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.clone(),
                _ => bail!("Нет ID категории"),
            };
            ensure!(
                digits(id.strip_prefix('c').unwrap_or(&id)),
                "Неверный ID категории"
            );
            result.push(json!({"id":id,"code":obj["code"],"title":obj["title"]}));
        }
        if let Some(kids) = n["children"].as_array() {
            nodes.extend(kids.iter().rev())
        }
    }
    Ok(json!({"categories":result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_money() {
        assert_eq!(kopecks("2 100,09").unwrap(), 210009);
        assert_eq!(money("0.1").unwrap(), "0.10");
        for bad in ["NaN", "1.333", "-1", "12.", "99999999999999999999"] {
            assert!(money(bad).is_err())
        }
    }
    #[test]
    fn confirmed_empty_not_a_failed_response() {
        assert!(offers("<html>Ошибка</html>").is_err());
        assert!(list("Ошибка", &Query::new()).is_err());
        let empty = "MteGrid.gridData.procedureOfferSearchCatalog = {};<span class='mte-grid-notfound'>Поданные оферты отсутствуют</span>";
        assert_eq!(offers(empty).unwrap()["offers_on_page"], 0);
    }
    #[test]
    fn many_items_one_offer() {
        let row = "<tr><td class='row-lotItem'>Бумага</td><td class='row-positionName'>А4</td><td class='row-remaining'>1</td><td class='row-priceNdsQuantity'>60</td><td class='row-priceQuantity'>50</td><td class='row-lotItemSum'>70</td><td class='row-offerCreateDate'>11:59 28.12.2026</td></tr>";
        let html = format!(
            "MteGrid.gridData.procedureOfferSearchCatalog = {{}};<div id='procedureOfferSearchCatalog'><table>{row}{row}<tr><td><span class='fullPriceNoPublic' data-price='120.00' data-max-price='140.00'></span></td></tr></table></div>"
        );
        let data = offers(&html).unwrap();
        assert_eq!(data["offers_on_page"], 1);
        assert_eq!(data["offers"][0]["items"].as_array().unwrap().len(), 2);
        assert_eq!(data["lowest_on_page"], "120.00");
    }
    #[test]
    fn missing_count_not_zero_and_filters_must_be_confirmed() {
        let html = r#"<script>MteGrid.gridData.Procedure = {"currentPage":"1","totalCount":1};</script>
        <div id="Procedure"><table><tr id="rowId-79"><td class="row-name">Бумага</td><td class="row-reestr_number">0001</td>
        <td class="row-max_sum">1 200.15</td><td class="row-customer">Школа</td><td class="row-status">Подача оферт</td>
        <td class="row-publication_date_time">11:15 29.12.2026</td><td class="row-offer_date_end">11:15 30.12.2026</td></tr></table></div>"#;
        let mut q = Query::from([("limit".into(), "50".into()), ("page".into(), "1".into())]);
        let row = list(html, &q).unwrap().rows.remove(0);
        assert_eq!(row.number, "0001");
        assert!(row.offer_count.is_none());
        q.insert("max_sum-from".into(), "500".into());
        assert!(list(html, &q).is_err());
    }
}
