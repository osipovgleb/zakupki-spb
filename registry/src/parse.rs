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

// Read the visible value, not the hidden form controls. In particular, both
// checked and unchecked requirements have a final input with value="1".
fn detail_sections(doc: &Html) -> Vec<Value> {
    let sections = selector(
        "#procedure-purchase-element, #procedure-customer-element, \
         #procedure-contact-element, #procedure-relatedContract-element",
    );
    let groups = selector(".form-group:not(.mte-form-hidden)");
    let mut result = Vec::new();
    for section in doc.select(&sections) {
        let Ok(title) = cell(section, "legend") else {
            continue;
        };
        let mut fields = Vec::new();
        for group in section.select(&groups) {
            // The summary and delivery block already show these fields.
            if matches!(
                group
                    .attr("id")
                    .and_then(|s| s.strip_prefix("procedure-purchase-")),
                Some(
                    "status-element"
                        | "reestrNumber-element"
                        | "procedureLotSubject-element"
                        | "procedureLotDescription-element"
                        | "procedureTotalPrice-element"
                        | "offerDateEnd-element"
                        | "supplyPlace-element"
                        | "supplyPeriod-element"
                        | "plannedExecutionDateTime-element"
                )
            ) {
                continue;
            }
            let (Ok(label), Ok(value)) = (cell(group, "label"), cell(group, ".formInfo")) else {
                continue;
            };
            if !label.is_empty() && !value.is_empty() {
                fields.push(json!({"label":label.trim_end_matches(':'),"value":value}));
            }
        }
        if !fields.is_empty() {
            result.push(json!({"title":title,"fields":fields}));
        }
    }
    result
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
        // Unit-price contracts explicitly omit the total column when the
        // quantity is unknown. A missing cell in a regular lot is still an error.
        let quantity = required("amount")?;
        let sum = if quantity.trim() == "Не определено" && !headers.contains(&"priceTotal")
        {
            None
        } else {
            Some(money(required("priceTotal")?)?)
        };
        items.push(json!({"name":required("name")?.trim(),"quantity":quantity,"unit":required("okeiLocal")?,
            "unit_price":money(required("price")?)?,"sum":sum,
            "okpd2":data.get("okpd2"),"kkn":data.get("categoryCodeV2"),"ktru":data.get("ktruCode"),
            "mnn":data.get("mnnCode"),"requirements":data.get("textRequirements"),
            "characteristics":characteristics,"restrictions":restrictions}));
    }
    ensure!(
        !items.is_empty() && digits(read("reestrNumber")?),
        "Карточка или позиции не найдены"
    );
    let mut files = vec![];
    for row in doc.select(&selector("#documents tr")) {
        let title = cell(row, ".formInfo").unwrap_or_default();
        // The site's file token is opaque. A replacement at the same URL
        // must not reuse the bytes of a previous version.
        let version = row
            .select(&selector("input[name$='[file][hash]']"))
            .next()
            .and_then(|e| e.attr("value"))
            .unwrap_or_default();
        for a in row.select(&selector("a[href]")) {
            if let Some(id) = a
                .attr("href")
                .and_then(|s| {
                    s.strip_prefix("/electronicshop/procedures/file/download/procedure-document/")
                })
                .map(|s| s.trim_end_matches('/'))
                .filter(|s| digits(s) && s.len() <= 18)
            {
                files.push(json!({"id":id,"name":text(a),"title":title,"version":version,"url":format!("{SITE}/procedures/file/download/procedure-document/{id}")}));
            }
        }
    }
    Ok(
        json!({"number":read("reestrNumber")?,"title":read("procedureLotSubject")?,"status":read("status")?,
        "max_sum":money(read("procedureTotalPrice")?)?,"deadline":stamp(&date(read("offerDateEnd")?)?),
        "delivery_place":purchase.get("supplyPlace"),"delivery_period":purchase.get("supplyPeriod"),
        "contract_deadline":purchase.get("plannedExecutionDateTime"),
        "description":purchase.get("procedureLotDescription"),"items":items,"files":files,
        "sections":detail_sections(&doc)}),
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
    fn purchase_sections_only_include_visible_extra_fields() {
        let doc = Html::parse_document(
            r#"
            <fieldset id="procedure-purchase-element"><legend>Условия</legend>
              <div class="form-group" id="procedure-purchase-supplyPlace-element">
                <label>Поставка</label><div class="formInfo">Улица</div>
              </div>
              <div class="form-group"><label>Требование:</label>
                <div class="formInfo">не установлен<input type="hidden" value="0">
                  <input type="checkbox" value="1"></div>
              </div>
              <div class="form-group mte-form-hidden"><label>ID</label><div class="formInfo">123</div></div>
            </fieldset>
            <fieldset id="procedure-customer-element"><legend>Заказчик</legend>
              <div class="form-group"><label>Название</label><div class="formInfo"><a>Школа № 1</a></div></div>
            </fieldset>
            <fieldset id="procedure-contact-element"><legend>Контакты</legend>
              <div class="form-group"><label>Факс</label><div class="formInfo"> </div></div>
              <div class="form-group"><label>Почта</label><div class="formInfo">info@example.org</div></div>
            </fieldset>
            <fieldset id="procedure-relatedContract-element"><legend>Контракт</legend></fieldset>"#,
        );
        assert_eq!(
            detail_sections(&doc),
            vec![
                json!({"title":"Условия","fields":[{"label":"Требование","value":"не установлен"}]}),
                json!({"title":"Заказчик","fields":[{"label":"Название","value":"Школа № 1"}]}),
                json!({"title":"Контакты","fields":[{"label":"Почта","value":"info@example.org"}]}),
            ]
        );
    }
    #[test]
    fn variable_volume_keeps_unit_prices_and_public_attachments() {
        let html = r#"
            <input name="procedure[purchase][reestrNumber]" value="000123">
            <input name="procedure[purchase][status]" value="Подача оферт">
            <input name="procedure[purchase][procedureLotSubject]" value="Билеты">
            <input name="procedure[purchase][procedureTotalPrice]" value="600 000.00">
            <input name="procedure[purchase][offerDateEnd]" value="30.12.2026 21:47">
            <input name="procedure[purchase][plannedExecutionDateTime]" value="31.12.2027">
            <table id="items"><tr><th class="price">Цена</th></tr>
              <tr class="lotItem"><td>
                <input name="procedure[lotItems][items][0][name]" value="Обмен">
                <input name="procedure[lotItems][items][0][amount]" value="Не определено">
                <input name="procedure[lotItems][items][0][okeiLocal]" value="усл. ед.">
                <input name="procedure[lotItems][items][0][price]" value="630.00">
              </td></tr>
            </table>
            <table id="documents"><tr><td class="formInfo">Проект</td>
              <td><input name="procedure[procedureDocuments][documents][0][file][hash]" value="token">
              <a href="/electronicshop/procedures/file/download/procedure-document/122">Проект.pdf</a>
              <a href="https://example.org/other">Другое</a></td></tr></table>"#;
        let data = detail(html).unwrap();
        assert_eq!(data["contract_deadline"], "31.12.2027");
        assert_eq!(data["items"][0]["unit_price"], "630.00");
        assert!(data["items"][0]["sum"].is_null());
        assert_eq!(data["files"].as_array().unwrap().len(), 1);
        assert_eq!(data["files"][0]["version"], "token");
        assert_eq!(data["files"][0]["id"], "122");
        assert_eq!(data["files"][0]["title"], "Проект");
        assert!(detail(&html.replace("Не определено", "3")).is_err());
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
