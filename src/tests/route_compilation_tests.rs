/// Tests to ensure route compilation and basic functionality
/// These tests focus on catching compilation errors in route modules

#[cfg(test)]
mod tests {
    
    #[test]
    fn test_all_route_modules_compile() {
        // Test that all main route modules compile
        let _auth_router = crate::routes::auth::router();
        let _documents_router = crate::routes::documents::router();
        let _labels_router = crate::routes::labels::router();
        let _metrics_router = crate::routes::metrics::router();
        let _prometheus_router = crate::routes::prometheus_metrics::router();
        let _queue_router = crate::routes::queue::router();
        let _search_router = crate::routes::search::router();
        let _settings_router = crate::routes::settings::router();
        let _sources_router = crate::routes::sources::router();
        let _users_router = crate::routes::users::router();
        let _webdav_router = crate::routes::webdav::router();
        let _ignored_files_router = crate::routes::ignored_files::ignored_files_routes();
    }
}