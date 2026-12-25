//! Turns a `PageQuery` into safe SQL parts. Sort and date fields come only from each entity's allow list,
//! so no text from the UI ever reaches the SQL string.

use crate::constants::common::{DATE_RANGE_MAX_DAYS, PAGE_SIZE_DEFAULT, PAGE_SIZE_MAX};
use crate::dtos::common::{Page, PageQuery, SortDirection};
use crate::errors::{AppError, AppResult, codes};
use crate::models::common::to_db_time;
use chrono::{Days, NaiveDate, NaiveTime};
use rusqlite::types::Value;

/// A field the UI may name (`createdAt`) and the column it maps to (`created_at`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub column: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SqlPage {
    pub order_by: String,
    /// Extra `WHERE` condition with `?` placeholders, matching `params`.
    pub filter: Option<String>,
    pub params: Vec<Value>,
    pub page: u32,
    pub page_size: u32,
    pub limit: u32,
    pub offset: u64,
}

/// Validates the query against the allowed fields. The first sort field is the default, newest first.
pub fn to_sql(query: &PageQuery, sorts: &[Field], dates: &[Field]) -> AppResult<SqlPage> {
    let page = query.page.unwrap_or(1);
    if page == 0 {
        return Err(AppError::validation("page starts at 1"));
    }
    let page_size = query.page_size.unwrap_or(PAGE_SIZE_DEFAULT);
    if !(1..=PAGE_SIZE_MAX).contains(&page_size) {
        return Err(AppError::validation(format!(
            "pageSize must be 1 to {PAGE_SIZE_MAX}"
        )));
    }

    let sort = match &query.sort_by {
        None => sorts
            .first()
            .copied()
            .ok_or_else(|| AppError::internal("no sort fields declared"))?,
        Some(name) => find(sorts, name)
            .ok_or_else(|| AppError::validation(format!("cannot sort by {name}")))?,
    };
    let direction = match query.sort_dir.unwrap_or_default() {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
    };

    let (filter, params) = date_filter(query, dates)?;
    Ok(SqlPage {
        order_by: format!("{} {direction}", sort.column),
        filter,
        params,
        page,
        page_size,
        limit: page_size,
        offset: u64::from(page - 1) * u64::from(page_size),
    })
}

/// One day (`dateFrom` only) or an inclusive range of whole UTC days, at most a year long.
fn date_filter(query: &PageQuery, dates: &[Field]) -> AppResult<(Option<String>, Vec<Value>)> {
    let Some(from) = query.date_from else {
        if query.date_to.is_some() {
            return Err(AppError::validation("dateTo needs dateFrom"));
        }
        return Ok((None, Vec::new()));
    };
    let to = query.date_to.unwrap_or(from);
    if from > to {
        return Err(AppError::new(
            codes::INVALID_DATE_RANGE,
            "dateFrom is after dateTo",
        ));
    }
    if (to - from).num_days() + 1 > DATE_RANGE_MAX_DAYS {
        return Err(AppError::validation(format!(
            "a date range is at most {DATE_RANGE_MAX_DAYS} days"
        )));
    }
    let field = match &query.date_field {
        None => dates
            .first()
            .copied()
            .ok_or_else(|| AppError::validation("this list has no date filter"))?,
        Some(name) => find(dates, name)
            .ok_or_else(|| AppError::validation(format!("cannot filter by {name}")))?,
    };
    let end = to
        .checked_add_days(Days::new(1))
        .ok_or_else(|| AppError::validation("dateTo is too late"))?;
    Ok((
        Some(format!("{0} >= ? AND {0} < ?", field.column)),
        vec![Value::Text(start_of(from)), Value::Text(start_of(end))],
    ))
}

fn start_of(day: NaiveDate) -> String {
    to_db_time(day.and_time(NaiveTime::MIN).and_utc())
}

fn find(fields: &[Field], name: &str) -> Option<Field> {
    fields.iter().copied().find(|f| f.name == name)
}

pub fn to_page<T>(items: Vec<T>, total_items: u64, sql: &SqlPage) -> Page<T> {
    let total_pages = total_items.div_ceil(u64::from(sql.page_size)) as u32;
    Page {
        items,
        page: sql.page,
        page_size: sql.page_size,
        total_items,
        total_pages,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SORTS: &[Field] = &[
        Field {
            name: "createdAt",
            column: "created_at",
        },
        Field {
            name: "code",
            column: "code",
        },
    ];
    const DATES: &[Field] = &[Field {
        name: "createdAt",
        column: "created_at",
    }];

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn defaults_to_first_page_newest_first() {
        let sql = to_sql(&PageQuery::default(), SORTS, DATES).unwrap();
        assert_eq!((sql.page, sql.page_size, sql.offset), (1, 50, 0));
        assert_eq!(sql.order_by, "created_at DESC");
        assert!(sql.filter.is_none());
    }

    #[test]
    fn maps_allowed_sorts_and_computes_offset() {
        let q = PageQuery {
            page: Some(3),
            page_size: Some(20),
            sort_by: Some("code".into()),
            sort_dir: Some(SortDirection::Asc),
            ..Default::default()
        };
        let sql = to_sql(&q, SORTS, DATES).unwrap();
        assert_eq!(
            (sql.order_by.as_str(), sql.offset, sql.limit),
            ("code ASC", 40, 20)
        );
    }

    #[test]
    fn rejects_unknown_fields_and_bad_sizes() {
        for q in [
            PageQuery {
                sort_by: Some("code; DROP TABLE x".into()),
                ..Default::default()
            },
            PageQuery {
                page: Some(0),
                ..Default::default()
            },
            PageQuery {
                page_size: Some(201),
                ..Default::default()
            },
            PageQuery {
                page_size: Some(0),
                ..Default::default()
            },
            PageQuery {
                date_from: Some(day("2026-01-01")),
                date_field: Some("deletedAt".into()),
                ..Default::default()
            },
            PageQuery {
                date_to: Some(day("2026-01-01")),
                ..Default::default()
            },
        ] {
            assert_eq!(
                to_sql(&q, SORTS, DATES).unwrap_err().code,
                "VALIDATION_FAILED",
                "{q:?}"
            );
        }
    }

    #[test]
    fn one_day_and_ranges_cover_whole_days() {
        let one = to_sql(
            &PageQuery {
                date_from: Some(day("2026-12-18")),
                ..Default::default()
            },
            SORTS,
            DATES,
        )
        .unwrap();
        assert_eq!(
            one.filter.as_deref(),
            Some("created_at >= ? AND created_at < ?")
        );
        assert_eq!(
            one.params,
            vec![
                Value::Text("2026-12-18T00:00:00.000Z".into()),
                Value::Text("2026-12-19T00:00:00.000Z".into())
            ]
        );
        let year = PageQuery {
            date_from: Some(day("2025-01-01")),
            date_to: Some(day("2025-12-31")),
            ..Default::default()
        };
        assert!(to_sql(&year, SORTS, DATES).is_ok());
        let too_long = PageQuery {
            date_from: Some(day("2024-01-01")),
            date_to: Some(day("2025-01-01")),
            ..Default::default()
        };
        assert_eq!(
            to_sql(&too_long, SORTS, DATES).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn reversed_range_is_its_own_code() {
        let q = PageQuery {
            date_from: Some(day("2026-02-01")),
            date_to: Some(day("2026-01-01")),
            ..Default::default()
        };
        assert_eq!(
            to_sql(&q, SORTS, DATES).unwrap_err().code,
            "INVALID_DATE_RANGE"
        );
    }

    #[test]
    fn page_counts_round_up() {
        let sql = to_sql(
            &PageQuery {
                page_size: Some(10),
                ..Default::default()
            },
            SORTS,
            DATES,
        )
        .unwrap();
        assert_eq!(to_page(vec![1, 2], 21, &sql).total_pages, 3);
        assert_eq!(to_page(Vec::<u8>::new(), 0, &sql).total_pages, 0);
    }
}
