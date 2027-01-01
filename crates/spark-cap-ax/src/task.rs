use std::time::Duration;

use spark_plugin_sdk::macos_ax::{AxCallError, ax_error_message};

pub(crate) fn clarify(err: AxCallError, action: &str) -> AxCallError {
    match err {
        AxCallError::Failed(detail) => {
            AxCallError::Failed(ax_error_message(&AxCallError::Failed(detail), action))
        }
        other => other,
    }
}

pub(crate) async fn blocking_within<T, F>(limit: Duration, work: F) -> Result<T, AxCallError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AxCallError> + Send + 'static,
{
    let captured = spark_core::bdd_fixture::active();
    let work = tokio::task::spawn_blocking(move || {
        spark_core::bdd_fixture::run_with_fixture(captured, work)
    });
    match tokio::time::timeout(limit, work).await {
        Ok(Ok(result)) => result,
        Ok(Err(join)) => Err(AxCallError::Failed(format!(
            "background task failed: {join}"
        ))),
        Err(_) => Err(AxCallError::Failed(ax_error_message(
            &AxCallError::Failed("timed out".to_owned()),
            "Accessibility call",
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn blocking_returns_the_closure_value() {
        let value = blocking_within(Duration::from_secs(1), || Ok::<_, AxCallError>(7))
            .await
            .unwrap();
        assert_eq!(value, 7);
    }

    #[tokio::test]
    async fn blocking_reports_a_bounded_timeout() {
        let err = blocking_within(Duration::from_millis(30), || {
            std::thread::sleep(Duration::from_millis(250));
            Ok::<_, AxCallError>(1)
        })
        .await
        .unwrap_err();
        assert!(matches!(err, AxCallError::Failed(message) if message.contains("timed out")));
    }
}
