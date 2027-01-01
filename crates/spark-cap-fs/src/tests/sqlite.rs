use super::sandbox;
use crate::fs_sqlite_query;

#[test]
fn read_only_query_returns_rows_and_rejects_writes() {
    let dir = tempfile::tempdir().unwrap();
    let mut scope = sandbox(dir.path());
    let db_path = dir.path().join("items.sqlite");
    scope.allowed_paths.push(dir.path().display().to_string());
    let connection = rusqlite::Connection::open(&db_path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE items (id INTEGER, name TEXT);
             INSERT INTO items VALUES (1, 'a');
             INSERT INTO items VALUES (2, 'b');",
        )
        .unwrap();
    drop(connection);

    let rows = fs_sqlite_query(
        &scope,
        &db_path,
        "SELECT id, name FROM items WHERE id = ? ORDER BY id",
        &["2".into()],
        10,
    )
    .unwrap();
    assert_eq!(rows, vec![vec!["2".to_owned(), "b".to_owned()]]);

    let err = fs_sqlite_query(&scope, &db_path, "DELETE FROM items", &[], 10).unwrap_err();
    assert!(err.to_string().contains("SELECT"), "{err}");
    let err = fs_sqlite_query(&scope, &db_path, "SELECT 1; DROP TABLE items", &[], 10).unwrap_err();
    assert!(err.to_string().contains("multiple"), "{err}");
    assert!(
        fs_sqlite_query(
            &scope,
            dir.path().join("missing.sqlite"),
            "SELECT 1",
            &[],
            1
        )
        .is_err()
    );
}
