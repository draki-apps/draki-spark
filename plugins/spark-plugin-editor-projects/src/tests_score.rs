use std::collections::HashMap;

use spark_plugin_guest::QueryInput;

use super::parse::parse_jetbrains_timed_with_home;
use super::score::score_workspace;
use super::tests::EditorHost;

#[test]
fn fuzzy_acronym_word_boundary_and_recency_boost_rank_sp_dr_duf() {
    let storage = r#"{"openedPathsList":{"entries":[
        {"folderUri":"file:///work/legacy-inspector"},
        {"folderUri":"file:///work/spark-plugins"},
        {"folderUri":"file:///work/draki-updater-fixture"},
        {"folderUri":"file:///work/draki"},
        {"folderUri":"file:///work/deep_unstructured_folder_bak"}
    ]}}"#;
    let host = EditorHost {
        files: HashMap::from([(
            "/acct/ada/Library/Application Support/Cursor/User/globalStorage/storage.json".into(),
            storage.as_bytes().to_vec(),
        )]),
        dirs: vec![
            "/work/legacy-inspector".into(),
            "/work/spark-plugins".into(),
            "/work/draki-updater-fixture".into(),
            "/work/draki".into(),
            "/work/deep_unstructured_folder_bak".into(),
        ],
        mtimes: HashMap::from([
            ("/work/legacy-inspector".into(), 1_000),
            ("/work/deep_unstructured_folder_bak".into(), 1_500),
            ("/work/spark-plugins".into(), 9_000),
            ("/work/draki-updater-fixture".into(), 9_500),
            ("/work/draki".into(), 9_900),
        ]),
        sql: "[]".into(),
    };

    let sp = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj sp".into(),
            trigger: Some("proj".into()),
            terms: "sp".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(sp[0].title, "spark-plugins");
    assert!(sp[0].score > sp[1].score);

    let dr = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj dr".into(),
            trigger: Some("proj".into()),
            terms: "dr".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(dr[0].title, "draki");
    assert_eq!(dr[1].title, "draki-updater-fixture");

    let duf = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj duf".into(),
            trigger: Some("proj".into()),
            terms: "duf".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(duf[0].title, "draki-updater-fixture");

    let recent = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj".into(),
            trigger: Some("proj".into()),
            terms: String::new(),
            limit: 3,
        },
    )
    .unwrap();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].title, "draki");
    assert_eq!(recent[1].title, "draki-updater-fixture");
    assert_eq!(recent[2].title, "spark-plugins");

    let camel = score_workspace(
        "duf",
        "DrakiUpdaterFixture",
        "/work/DrakiUpdaterFixture",
        "Zed",
        0,
    );
    let subseq = score_workspace(
        "spkplg",
        "spark-plugins",
        "/work/spark-plugins",
        "Cursor",
        0,
    );
    assert!(camel.is_some());
    assert!(subseq.is_some());
    assert!(score_workspace("zzzz", "spark-plugins", "/work/spark-plugins", "Cursor", 0).is_none());
}

#[test]
fn jetbrains_activation_timestamps_order_most_recent_first() {
    let xml = r#"
<application>
  <component name="RecentProjectsManager">
    <option name="additionalInfo">
      <map>
        <entry key="$USER_HOME$/repos/older-proj">
          <value>
            <RecentProjectMetaInfo>
              <option name="activationTimestamp" value="1700000001000" />
            </RecentProjectMetaInfo>
          </value>
        </entry>
        <entry key="$USER_HOME$/repos/newer-proj">
          <value>
            <RecentProjectMetaInfo>
              <option name="activationTimestamp" value="1700000999000" />
            </RecentProjectMetaInfo>
          </value>
        </entry>
      </map>
    </option>
  </component>
</application>
"#;
    let parsed = parse_jetbrains_timed_with_home(xml, Some("/acct/ada"));
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].0, "/acct/ada/repos/newer-proj");
    assert_eq!(parsed[0].1, 1_700_000_999_000);
    assert_eq!(parsed[1].0, "/acct/ada/repos/older-proj");
}
