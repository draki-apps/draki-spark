pub(crate) fn sample_kubeconfig() -> &'static str {
    r#"
apiVersion: v1
kind: Config
clusters:
- cluster:
    server: https://prod.example.com
  name: prod-cluster
- name: dev-cluster
  cluster:
    server: https://dev.example.com
contexts:
# active workload
- context:
    cluster: prod-cluster
    namespace: "payments"
    user: prod-user
  name: prod
- name: dev
  context:
    cluster: dev-cluster
    user: dev-user
- name: quoted
  context: {cluster: edge-cluster, namespace: 'edge-ns', user: edge}
current-context: prod
users:
- name: prod-user
  user:
    token: secret
"#
}

pub(crate) fn sample_pods() -> &'static str {
    r#"{
      "items": [
        {
          "metadata": {"name": "nginx", "namespace": "default"},
          "spec": {"containers": [{"name": "nginx", "ports": [{"containerPort": 80}]}]},
          "status": {
            "phase": "Running",
            "podIP": "10.1.0.8",
            "containerStatuses": [{
              "name": "nginx",
              "ready": true,
              "restartCount": 3,
              "state": {"running": {"startedAt": "2024-01-01T00:00:00Z"}}
            }]
          }
        },
        {
          "metadata": {"name": "broken", "namespace": "default"},
          "spec": {"containers": [{"name": "app"}]},
          "status": {
            "phase": "Running",
            "containerStatuses": [{
              "ready": false,
              "restartCount": 5,
              "state": {"waiting": {"reason": "CrashLoopBackOff"}}
            }]
          }
        },
        {
          "metadata": {"name": "wait", "namespace": "jobs"},
          "spec": {"containers": [{"name": "job"}, {"name": "sidecar"}]},
          "status": {"phase": "Pending"}
        },
        {
          "metadata": {"name": "postgres-0", "namespace": "data"},
          "spec": {"containers": [{"name": "postgres", "ports": [{"containerPort": 5432}]}]},
          "status": {
            "phase": "Running",
            "podIP": "10.1.0.9",
            "containerStatuses": [{
              "ready": true,
              "restartCount": 0,
              "state": {"running": {}}
            }]
          }
        }
      ]
    }"#
}

pub(crate) fn sample_services() -> &'static str {
    r#"{
      "items": [
        {
          "metadata": {"name": "api-gateway", "namespace": "edge"},
          "spec": {"ports": [
            {"name": "http", "port": 80, "targetPort": 8080, "protocol": "TCP"},
            {"name": "https", "port": 443, "targetPort": 8443}
          ]}
        },
        {
          "metadata": {"name": "postgres", "namespace": "data"},
          "spec": {"ports": [{"port": 5432, "targetPort": 5432}]}
        }
      ]
    }"#
}
