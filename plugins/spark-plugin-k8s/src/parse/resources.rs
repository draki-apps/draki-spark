use serde_json::Value;

use super::query::{is_safe_k8s_token, parse_port_token};
use crate::model::{PodRecord, ServiceRecord};

pub(crate) fn parse_pod_list(text: &str) -> Result<Vec<PodRecord>, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "parse pod list".to_owned())?;
    let items = list_items(&value)?;
    Ok(items.iter().filter_map(parse_pod).collect())
}

pub(crate) fn parse_service_list(text: &str) -> Result<Vec<ServiceRecord>, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "parse service list".to_owned())?;
    let items = list_items(&value)?;
    Ok(items.iter().filter_map(parse_service).collect())
}

pub(crate) fn parse_namespace_lines(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let mut name = line.trim();
        if let Some(rest) = name.strip_prefix("namespace/") {
            name = rest.trim();
        }
        if is_safe_k8s_token(name) && !names.iter().any(|existing| existing == name) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names
}

fn list_items(value: &Value) -> Result<&[Value], String> {
    match value.get("items") {
        Some(items) if items.is_null() => Ok(&[]),
        Some(items) => items
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| "kubernetes list items are not an array".to_owned()),
        None if value.is_object() => Ok(&[]),
        None => Err("kubernetes list is missing items".to_owned()),
    }
}

fn parse_pod(item: &Value) -> Option<PodRecord> {
    let name = item.pointer("/metadata/name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let namespace = item
        .pointer("/metadata/namespace")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|namespace| !namespace.is_empty())
        .unwrap_or("default");
    let ip = item
        .pointer("/status/podIP")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    Some(PodRecord {
        name: name.to_owned(),
        namespace: namespace.to_owned(),
        status: pod_status(item),
        ready: ready_fraction(item),
        restarts: restart_total(item),
        ip,
        ports: container_ports(item),
    })
}

fn parse_service(item: &Value) -> Option<ServiceRecord> {
    let name = item.pointer("/metadata/name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let namespace = item
        .pointer("/metadata/namespace")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|namespace| !namespace.is_empty())
        .unwrap_or("default");
    Some(ServiceRecord {
        name: name.to_owned(),
        namespace: namespace.to_owned(),
        ports: service_ports(item),
    })
}

fn pod_status(item: &Value) -> String {
    let mut waiting = Vec::new();
    if let Some(statuses) = item
        .pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
    {
        for status in statuses {
            if let Some(reason) = status
                .pointer("/state/waiting/reason")
                .and_then(|value| value.as_str())
                .filter(|reason| !reason.is_empty())
            {
                waiting.push(reason);
            }
        }
    }
    if let Some(reason) = waiting
        .iter()
        .copied()
        .find(|reason| *reason == "CrashLoopBackOff")
    {
        return reason.to_owned();
    }
    if let Some(reason) = waiting.first() {
        return (*reason).to_owned();
    }
    item.pointer("/status/phase")
        .and_then(|value| value.as_str())
        .filter(|phase| !phase.is_empty())
        .unwrap_or("Unknown")
        .to_owned()
}

fn ready_fraction(item: &Value) -> String {
    if let Some(statuses) = item
        .pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
    {
        let ready = statuses
            .iter()
            .filter(|status| {
                status
                    .get("ready")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
            })
            .count();
        return format!("{ready}/{}", statuses.len());
    }
    let total = item
        .pointer("/spec/containers")
        .and_then(|value| value.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    format!("0/{total}")
}

fn restart_total(item: &Value) -> u64 {
    item.pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
        .map(|statuses| {
            statuses
                .iter()
                .map(|status| {
                    status
                        .get("restartCount")
                        .and_then(|value| value.as_u64())
                        .unwrap_or(0)
                })
                .sum()
        })
        .unwrap_or(0)
}

fn container_ports(item: &Value) -> Vec<u16> {
    let mut ports = Vec::new();
    let Some(containers) = item
        .pointer("/spec/containers")
        .and_then(|value| value.as_array())
    else {
        return ports;
    };
    for container in containers {
        let Some(port_list) = container.get("ports").and_then(|value| value.as_array()) else {
            continue;
        };
        push_unique_ports(&mut ports, port_list, "containerPort");
    }
    ports.sort_unstable();
    ports
}

fn service_ports(item: &Value) -> Vec<u16> {
    let mut ports = Vec::new();
    let Some(port_list) = item
        .pointer("/spec/ports")
        .and_then(|value| value.as_array())
    else {
        return ports;
    };
    push_unique_ports(&mut ports, port_list, "port");
    ports.sort_unstable();
    ports
}

fn push_unique_ports(ports: &mut Vec<u16>, port_list: &[Value], field: &str) {
    for port in port_list {
        if let Some(number) = json_u16(port.get(field))
            && !ports.contains(&number)
        {
            ports.push(number);
        }
    }
}

fn json_u16(value: Option<&Value>) -> Option<u16> {
    let value = value?;
    if let Some(number) = value.as_u64() {
        return u16::try_from(number).ok();
    }
    value.as_str().and_then(parse_port_token)
}
