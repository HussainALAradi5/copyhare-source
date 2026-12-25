//! Shared SQLite access for every persisted model: find, page, insert, update, soft delete.
//! Table and column names come only from each entity's constants; values always travel as parameters.

use super::Database;
use crate::dtos::common::{Page, PageQuery};
use crate::errors::{AppError, AppResult};
use crate::models::common::{BaseEntity, db_now, to_db_time};
use crate::utilities::common::code_generator::next_code;
use crate::utilities::common::pagination::{Field, to_page, to_sql};
use rusqlite::params_from_iter;
use rusqlite::types::Value;
use std::marker::PhantomData;
use uuid::Uuid;

pub const BASE_COLUMNS: &[&str] = &["id", "code", "created_at", "updated_at", "deleted_at"];

/// A persisted model: its table, its own columns (besides the base ones), and how it maps to a row.
pub trait Entity: Sized {
    const TABLE: &'static str;
    const CODE_PREFIX: &'static str;
    /// Own columns, in the order `values` returns them.
    const COLUMNS: &'static [&'static str];
    /// Fields the UI may sort by; the first is the default.
    const SORTS: &'static [Field];
    /// Fields the UI may filter by date; the first is the default.
    const DATES: &'static [Field];

    fn base(&self) -> &BaseEntity;
    fn base_mut(&mut self) -> &mut BaseEntity;
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self>;
    fn values(&self) -> Vec<Value>;
}

pub struct BaseRepository<'a, E: Entity> {
    db: &'a Database,
    entity: PhantomData<E>,
}

impl<'a, E: Entity> BaseRepository<'a, E> {
    pub fn new(db: &'a Database) -> Self {
        Self {
            db,
            entity: PhantomData,
        }
    }

    /// One row by id, ignoring soft-deleted rows.
    pub fn find_by_id(&self, id: Uuid) -> AppResult<Option<E>> {
        let sql = format!(
            "SELECT * FROM {} WHERE id = ?1 AND deleted_at IS NULL",
            E::TABLE
        );
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let mut rows = statement.query_map([id.to_string()], |row| E::from_row(row))?;
            Ok(rows.next().transpose()?)
        })
    }

    /// A page of live rows with the allowed sort, date filter, and paging applied in SQL.
    pub fn page(&self, query: &PageQuery) -> AppResult<Page<E>> {
        let sql = to_sql(query, E::SORTS, E::DATES)?;
        let mut condition = String::from("deleted_at IS NULL");
        if let Some(filter) = &sql.filter {
            condition.push_str(" AND ");
            condition.push_str(filter);
        }
        let count_sql = format!("SELECT count(*) FROM {} WHERE {condition}", E::TABLE);
        let rows_sql = format!(
            "SELECT * FROM {} WHERE {condition} ORDER BY {}, id DESC LIMIT {} OFFSET {}",
            E::TABLE,
            sql.order_by,
            sql.limit,
            sql.offset
        );
        self.db.with_conn(|c| {
            let total: i64 =
                c.query_row(&count_sql, params_from_iter(&sql.params), |row| row.get(0))?;
            let mut statement = c.prepare(&rows_sql)?;
            let items = statement
                .query_map(params_from_iter(&sql.params), |row| E::from_row(row))?
                .collect::<rusqlite::Result<Vec<E>>>()?;
            Ok(to_page(items, total as u64, &sql))
        })
    }

    /// Sets the code and times, inserts in one transaction with the code counter, returns the saved entity.
    pub fn insert(&self, mut entity: E) -> AppResult<E> {
        let columns: Vec<&str> = BASE_COLUMNS.iter().chain(E::COLUMNS).copied().collect();
        let marks = vec!["?"; columns.len()].join(", ");
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({marks})",
            E::TABLE,
            columns.join(", ")
        );
        self.db.transaction(|tx| {
            let now = db_now();
            let base = entity.base_mut();
            base.code = next_code(tx, E::CODE_PREFIX)?;
            base.created_at = now;
            base.updated_at = now;
            base.deleted_at = None;
            let mut values = base_values(entity.base());
            values.extend(entity.values());
            tx.execute(&sql, params_from_iter(values))?;
            Ok(())
        })?;
        Ok(entity)
    }

    /// Updates the own columns of a live row and sets `updatedAt`.
    pub fn update(&self, mut entity: E) -> AppResult<E> {
        let sets: Vec<String> = E::COLUMNS
            .iter()
            .map(|c| format!("{c} = ?"))
            .chain(["updated_at = ?".into()])
            .collect();
        let sql = format!(
            "UPDATE {} SET {} WHERE id = ? AND deleted_at IS NULL",
            E::TABLE,
            sets.join(", ")
        );
        entity.base_mut().updated_at = db_now();
        let mut values = entity.values();
        values.push(Value::Text(to_db_time(entity.base().updated_at)));
        values.push(Value::Text(entity.base().id.to_string()));
        let changed = self
            .db
            .with_conn(|c| Ok(c.execute(&sql, params_from_iter(values))?))?;
        if changed == 0 {
            return Err(AppError::not_found(E::TABLE));
        }
        Ok(entity)
    }

    /// Hides the row from lists and lookups by setting `deletedAt`.
    pub fn soft_delete(&self, id: Uuid) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
            E::TABLE
        );
        let now = to_db_time(db_now());
        let changed = self
            .db
            .with_conn(|c| Ok(c.execute(&sql, [now, id.to_string()])?))?;
        if changed == 0 {
            return Err(AppError::not_found(E::TABLE));
        }
        Ok(())
    }
}

fn base_values(base: &BaseEntity) -> Vec<Value> {
    vec![
        Value::Text(base.id.to_string()),
        Value::Text(base.code.clone()),
        Value::Text(to_db_time(base.created_at)),
        Value::Text(to_db_time(base.updated_at)),
        base.deleted_at
            .map_or(Value::Null, |t| Value::Text(to_db_time(t))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::common::SortDirection;
    use chrono::Utc;

    #[derive(Debug, Clone, PartialEq)]
    struct Note {
        base: BaseEntity,
        title: String,
    }

    impl Entity for Note {
        const TABLE: &'static str = "notes";
        const CODE_PREFIX: &'static str = "NTE";
        const COLUMNS: &'static [&'static str] = &["title"];
        const SORTS: &'static [Field] = &[
            Field {
                name: "createdAt",
                column: "created_at",
            },
            Field {
                name: "title",
                column: "title",
            },
        ];
        const DATES: &'static [Field] = &[Field {
            name: "createdAt",
            column: "created_at",
        }];

        fn base(&self) -> &BaseEntity {
            &self.base
        }
        fn base_mut(&mut self) -> &mut BaseEntity {
            &mut self.base
        }
        fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
            Ok(Self {
                base: BaseEntity::from_row(row)?,
                title: row.get("title")?,
            })
        }
        fn values(&self) -> Vec<Value> {
            vec![Value::Text(self.title.clone())]
        }
    }

    fn setup() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|c| {
            Ok(c.execute_batch(
                "CREATE TABLE notes (id TEXT PRIMARY KEY, code TEXT NOT NULL UNIQUE, created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL, deleted_at TEXT, title TEXT NOT NULL)",
            )?)
        })
        .unwrap();
        db
    }

    fn note(title: &str) -> Note {
        Note {
            base: BaseEntity::new(),
            title: title.into(),
        }
    }

    #[test]
    fn insert_sets_code_and_find_reads_it_back() {
        let db = setup();
        let repo = BaseRepository::<Note>::new(&db);
        let saved = repo.insert(note("first")).unwrap();
        assert_eq!(saved.base.code, "NTE-000001");
        assert_eq!(repo.find_by_id(saved.base.id).unwrap(), Some(saved));
        assert_eq!(repo.find_by_id(Uuid::now_v7()).unwrap(), None);
    }

    #[test]
    fn update_changes_columns_and_time() {
        let db = setup();
        let repo = BaseRepository::<Note>::new(&db);
        let mut saved = repo.insert(note("old")).unwrap();
        let created = saved.base.updated_at;
        saved.title = "new".into();
        let updated = repo.update(saved).unwrap();
        assert!(updated.base.updated_at >= created);
        assert_eq!(
            repo.find_by_id(updated.base.id).unwrap().unwrap().title,
            "new"
        );
        assert_eq!(
            repo.update(note("never saved")).unwrap_err().code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn soft_deleted_rows_disappear_from_find_and_page() {
        let db = setup();
        let repo = BaseRepository::<Note>::new(&db);
        let gone = repo.insert(note("gone")).unwrap();
        repo.insert(note("kept")).unwrap();
        repo.soft_delete(gone.base.id).unwrap();
        assert_eq!(repo.find_by_id(gone.base.id).unwrap(), None);
        let page = repo.page(&PageQuery::default()).unwrap();
        assert_eq!(
            (page.total_items, page.items[0].title.as_str()),
            (1, "kept")
        );
        assert_eq!(
            repo.soft_delete(gone.base.id).unwrap_err().code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn pages_sort_and_filter_in_sql() {
        let db = setup();
        let repo = BaseRepository::<Note>::new(&db);
        for title in ["c", "a", "b"] {
            repo.insert(note(title)).unwrap();
        }
        let query = PageQuery {
            page_size: Some(2),
            sort_by: Some("title".into()),
            sort_dir: Some(SortDirection::Asc),
            ..Default::default()
        };
        let first = repo.page(&query).unwrap();
        assert_eq!(
            first
                .items
                .iter()
                .map(|n| n.title.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!((first.total_items, first.total_pages), (3, 2));
        let second = repo
            .page(&PageQuery {
                page: Some(2),
                ..query
            })
            .unwrap();
        assert_eq!(second.items[0].title, "c");

        let today = Utc::now().date_naive();
        let filtered = repo
            .page(&PageQuery {
                date_from: Some(today),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(filtered.total_items, 3);
        let yesterday = today.pred_opt().unwrap();
        let none = repo
            .page(&PageQuery {
                date_from: Some(yesterday),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(none.total_items, 0);
    }
}
