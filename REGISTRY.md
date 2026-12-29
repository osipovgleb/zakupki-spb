# Запросы к площадке

Базовый адрес `http://estore.gz-spb.ru/electronicshop/`. Для открытых данных хватает GET без входа и Chromium. Это интерфейс сайта, его разметка может измениться. Локальные методы `/v1/*` принимают POST с JSON и доступны внутри Docker. Снаружи используйте MCP.

| Инструмент | Путь относительно базового адреса | Ответ |
| --- | --- | --- |
| `search`, `pick` | `catalog/procedure/index/` | HTML таблицы и метаданные `MteGrid.gridData.Procedure` |
| `detail` | `procedure/form/view/{id}/` | HTML карточки с позициями, условиями и ссылками на документы |
| `offers` | `procedure/{id}/search?withNds=1&view=true` | HTML оферт, одна оферта может содержать много строк |
| `categories` | `mte/classifier/selector/category-search?search=…` | JSON классификатора |

[Пример списка по ИНН заказчика](http://estore.gz-spb.ru/electronicshop/catalog/procedure/index/?dir=desc&inn=7802942961&limit=50&order=publication_date_time&page=1&status_id=3). У закупки есть реестровый номер `number` и внутренний `id` из ссылки на карточку. Для получения оферт и состава нужен `id`.

| Поле в `search` | Параметр сайта | Значение |
| --- | --- | --- |
| `keywords`, `item`, `number` | `keywords`, `positionName`, `reestrNumber` | Общий поиск, наименование позиции, номер |
| `status` | `status_id` | По умолчанию `"3"` для подачи оферт. `"all"` убирает параметр |
| `categories` | `category[ID]=ID` | ID из ответа `categories` |
| `filters.inn` | `inn` | ИНН заказчика из 10 цифр |
| `filters.law` | `federalLaw` | 44 → 1, 223 → 2 |
| `filters.min`, `filters.max` | `max_sum-from`, `max_sum-to` | Рубли строкой, до двух знаков после запятой |
| `filters.published_from`, `filters.published_to` | `publication_date_time-from`, `publication_date_time-to` | ДД.ММ.ГГГГ |
| `filters.deadline_from`, `filters.deadline_to` | `offer_date_end-from`, `offer_date_end-to` | ДД.ММ.ГГГГ |
| `page`, `limit` | `page`, `limit` | С первой страницы, по 10, 25 или 50 |
| `order`, `dir` | `order`, `dir` | `publication_date_time`, `offer_date_end` или `max_sum` и `asc` либо `desc` |

`filters.max_offers` применяется локально. Число совпадений на странице может быть меньше числа строк на сайте. `pick` дополнительно проверяет дедлайн по Москве, названия и число часов до закрытия. Если следующий запрос страницы не выполнен из-за лимита, `all_pages_read` будет `false`. Для точного обхода есть `search` с `next_page`.

`offers` возвращает число и минимум на прочитанной странице. Сопоставьте их с количеством в свежем списке, прежде чем делать вывод о конкуренции. Непонятный ответ или ошибка соединения не означает отсутствие предложений. `history` содержит только наблюдавшиеся изменения полученных данных, включая снимки опубликованных оферт. Повтор одного и того же состояния подряд не создаёт новый снимок. Если пришёл `history_warning`, данные получены, но не записаны.

Код преобразования параметров находится в [search.rs](registry/src/search.rs), разбора ответов в [parse.rs](registry/src/parse.rs).
