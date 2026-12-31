//! Sample data behind `purple --demo`.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::app::{App, GroupBy, PingStatus, SortMode, SyncRecord, ViewMode};
use crate::containers;
use crate::history::ConnectionHistory;
use crate::mcp_policy::Limit;
use crate::providers::config::ProviderConfig;
use crate::snippet::SnippetStore;
use crate::ssh_config::model::SshConfigFile;
use crate::ssh_keys::SshKeyInfo;
use crate::tunnel_live::TunnelLiveSnapshot;

/// The demo hosts. `{stale}` marks where the time of a stale host goes.
const DEMO_SSH_CONFIG: &str = "\
# Infrastructure

Host bastion-ams
  HostName 140.82.121.3
  User ops
  DynamicForward 1080
  LocalForward 8443 internal.corp:443
  IdentityFile ~/.ssh/id_ed25519
  # purple:tags production,vpn
  # purple:askpass keychain

Host db-primary
  HostName 10.30.1.5
  User postgres
  Port 5433
  ProxyJump bastion-ams
  LocalForward 5432 localhost:5432
  LocalForward 9090 localhost:9090
  # purple:tags production,database
  # purple:askpass op://vault/prod-db

Host db-proton
  HostName db1.example.com
  User dba
  ProxyJump bastion-ams
  # purple:tags production,database
  # purple:askpass proton:Production/db-server/password

Host monitoring
  HostName 10.30.2.10
  User admin
  ProxyJump bastion-ams
  LocalForward 3000 localhost:3000
  # purple:tags production,monitoring

Host gateway-vpn
  HostName 185.199.108.5
  User openvpn
  DynamicForward 1081
  # purple:tags infra,vpn
  # purple:vault-ssh ssh-client-signer/sign/infra

Host podman-edge
  HostName 10.20.30.40
  User core
  # purple:tags edge,podman
  # purple:meta os=Fedora CoreOS 41,runtime=podman 5.8

# EU production (work yubikey)

Host prod-eu1
  HostName 195.144.107.61
  User ops
  IdentityFile ~/.ssh/yubikey_work
  # purple:tags production,api,eu
  # purple:vault-ssh ssh-client-signer/sign/admin

Host prod-eu2
  HostName 195.144.107.62
  User ops
  IdentityFile ~/.ssh/yubikey_work
  # purple:tags production,api,eu
  # purple:vault-ssh ssh-client-signer/sign/admin

# Customer environment (customer-x identity)

Host customer-jump
  HostName 198.51.100.10
  User contractor
  IdentityFile ~/.ssh/customer-x
  # purple:tags customer,bastion
  # purple:askpass keychain

Host customer-db-1
  HostName 198.51.100.20
  User dbadmin
  ProxyJump customer-jump
  IdentityFile ~/.ssh/customer-x
  # purple:tags customer,database

# Legacy

Host legacy-prod
  HostName 203.0.113.45
  User root
  IdentityFile ~/.ssh/id_rsa_legacy
  # purple:tags production,legacy

# AWS EC2

Host aws-api-prod
  HostName 52.47.100.23
  User ec2-user
  ProxyJump bastion-ams
  IdentityFile ~/.ssh/id_ed25519
  # purple:tags production,api
  # purple:provider aws:i-0a1b2c3d4e5f60001
  # purple:meta region=us-east-1,instance=t3.medium,os=Amazon Linux 2023,status=running
  # purple:vault-ssh ssh-client-signer/sign/admin

Host aws-api-staging
  HostName 52.47.100.24
  User ec2-user
  # purple:tags staging,api
  # purple:provider aws:i-0a1b2c3d4e5f60002
  # purple:meta region=us-east-1,instance=t3.small,os=Amazon Linux 2023,status=running

Host aws-worker-eu
  HostName i-0a1b2c3d4e5f60003
  User ec2-user
  ProxyCommand sh -c \"aws ssm start-session --target %h --document-name AWS-StartSSHSession --parameters 'portNumber=%p' --profile production --region eu-central-1\"
  # purple:tags production,worker
  # purple:provider aws:i-0a1b2c3d4e5f60003
  # purple:meta region=eu-central-1,instance=c6i.large,os=Ubuntu 22.04,status=running,via=Session Manager

Host aws-batch-us
  HostName 52.47.100.25
  User ec2-user
  # purple:tags production,batch
  # purple:provider aws:i-0a1b2c3d4e5f60004
  # purple:meta region=us-east-1,instance=c6i.xlarge,os=Amazon Linux 2023,status=running

Host aws-ml-eu
  HostName 3.120.55.18
  User ec2-user
  LocalForward 8888 localhost:8888
  # purple:tags ml
  # purple:provider aws:i-0a1b2c3d4e5f60005
  # purple:meta region=eu-central-1,instance=g5.xlarge,os=Ubuntu 22.04,status=running

Host aws-cache-eu
  HostName 3.120.55.19
  User ec2-user
  # purple:tags cache
  # purple:provider aws:i-0a1b2c3d4e5f60006
  # purple:meta region=eu-central-1,instance=r6i.large,os=Amazon Linux 2023,status=stopped
  # purple:stale {stale}

# DigitalOcean

Host do-work-web-ams
  HostName 104.248.38.91
  User deploy
  LocalForward 8084 localhost:80
  # purple:tags production,web
  # purple:provider digitalocean:work:382010
  # purple:meta region=ams3,size=s-2vcpu-4gb,image=Ubuntu 22.04,status=active

Host do-work-staging-ams
  HostName 104.248.38.92
  User deploy
  LocalForward 5432 localhost:5432
  # purple:tags staging,web
  # purple:provider digitalocean:work:382011
  # purple:meta region=ams3,size=s-2vcpu-4gb,image=Ubuntu 22.04,status=active

Host do-work-worker-ams
  HostName 104.248.38.93
  User deploy
  # purple:tags worker
  # purple:provider digitalocean:work:382012
  # purple:meta region=ams3,size=s-1vcpu-2gb,image=Ubuntu 22.04,status=active

Host do-work-ci-runner
  HostName 104.248.38.94
  User gitlab
  ProxyJump bastion-ams
  # purple:tags ci
  # purple:provider digitalocean:work:382013
  # purple:meta region=ams3,size=s-4vcpu-8gb,image=Ubuntu 22.04,status=active

Host do-personal-blog
  HostName 167.99.42.10
  User root
  # purple:tags personal,web
  # purple:provider digitalocean:personal:482001
  # purple:meta region=ams3,size=s-1vcpu-1gb,image=Ubuntu 22.04,status=active

Host do-personal-mail
  HostName 167.99.42.11
  User root
  # purple:tags personal,mail
  # purple:provider digitalocean:personal:482002
  # purple:meta region=fra1,size=s-1vcpu-2gb,image=Ubuntu 22.04,status=active

# Proxmox VE

Host pve-web-01
  HostName 192.168.1.20
  User root
  # purple:tags web,internal
  # purple:provider proxmox:100
  # purple:meta node=pve1,type=qemu,specs=4c/8GiB,os=Debian 12,status=running

Host pve-web-02
  HostName 192.168.1.21
  User root
  # purple:tags web,internal
  # purple:provider proxmox:101
  # purple:meta node=pve1,type=qemu,specs=4c/8GiB,os=Debian 12,status=running

Host pve-db-01
  HostName 192.168.1.30
  User postgres
  LocalForward 5432 localhost:5432
  # purple:tags database,internal
  # purple:provider proxmox:102
  # purple:meta node=pve1,type=qemu,specs=8c/32GiB,os=Debian 12,status=running

Host pve-db-02
  HostName 192.168.1.31
  User postgres
  LocalForward 5433 localhost:5432
  # purple:tags database,internal
  # purple:provider proxmox:103
  # purple:meta node=pve2,type=qemu,specs=8c/32GiB,os=Debian 12,status=running

Host pve-redis
  HostName 192.168.1.40
  User redis
  LocalForward 6379 localhost:6379
  # purple:tags cache,internal
  # purple:provider proxmox:104
  # purple:meta node=pve1,type=lxc,specs=2c/4GiB,os=Debian 12,status=running

Host pve-mail
  HostName 192.168.1.50
  User mail
  # purple:tags mail,internal
  # purple:provider proxmox:105
  # purple:meta node=pve2,type=lxc,specs=2c/4GiB,os=Debian 12,status=running

Host pve-monitor
  HostName 192.168.1.60
  User admin
  LocalForward 3000 localhost:3000
  LocalForward 9090 localhost:9090
  # purple:tags monitoring,internal
  # purple:provider proxmox:106
  # purple:meta node=pve2,type=qemu,specs=4c/8GiB,os=Ubuntu 22.04,status=running

Host pve-backup
  HostName 192.168.1.70
  User backup
  # purple:tags backup,internal
  # purple:provider proxmox:107
  # purple:meta node=pve2,type=lxc,specs=2c/8GiB,os=Debian 12,status=stopped
  # purple:stale {stale}

# Teleport

Host tp-db-1
  HostName db-1
  Port 3022
  User root
  ProxyCommand \"/usr/local/bin/tsh\" proxy ssh --cluster=teleport.example.com --proxy=teleport.example.com:443 %r@%h:%p
  UserKnownHostsFile ~/.tsh/known_hosts
  IdentityFile ~/.tsh/keys/teleport.example.com/demo
  CertificateFile ~/.tsh/keys/teleport.example.com/demo-ssh/teleport.example.com-cert.pub
  # purple:tags database
  # purple:provider teleport:6a3d1f5e-1111-4a2b-9c3d-000000000001
  # purple:provider_tags env:prod,role:db
  # purple:meta cluster=teleport.example.com,address=10.0.0.5:3022

Host tp-legacy-1
  HostName legacy-1
  User root
  ProxyCommand \"/usr/local/bin/tsh\" proxy ssh --cluster=teleport.example.com --proxy=teleport.example.com:443 %r@%h:%p
  UserKnownHostsFile ~/.tsh/known_hosts
  IdentityFile ~/.tsh/keys/teleport.example.com/demo
  CertificateFile ~/.tsh/keys/teleport.example.com/demo-ssh/teleport.example.com-cert.pub
  # purple:provider teleport:6a3d1f5e-1111-4a2b-9c3d-000000000002
  # purple:provider_tags env:prod
  # purple:meta cluster=teleport.example.com,address=10.0.0.6:22,type=openssh

# NetBox

Host nb-core-sw01
  HostName 10.40.0.11
  User root
  # purple:provider netbox:device-101
  # purple:provider_tags prod,ssh
  # purple:meta location=ams1,role=server,os=ubuntu-24.04,type=PowerEdge R650,status=active

Host nb-app-01
  HostName 10.40.0.21
  User root
  LocalForward 9443 localhost:443
  # purple:provider netbox:vm-2044
  # purple:provider_tags prod,ssh
  # purple:meta location=ams1,role=server,os=debian-13,cluster=prod-vmw,status=active

Host pve-*
  User ops
  Tag hypervisor
  AddKeysToAgent yes
  IdentitiesOnly yes
  PubkeyAcceptedAlgorithms ssh-ed25519,rsa-sha2-512
  ForwardAgent no
  StrictHostKeyChecking accept-new
  HashKnownHosts yes
  Ciphers aes256-gcm@openssh.com,chacha20-poly1305@openssh.com
  ServerAliveInterval 60
  ServerAliveCountMax 3
  ControlMaster auto
  ControlPath ~/.ssh/cm/%r@%h:%p
  ControlPersist 10m
  SetEnv TERM=xterm-256color
  LogLevel INFO

Match originalhost pve-*
  IdentityFile ~/.ssh/id_pve
  Compression yes

Match tagged hypervisor
  # purple:tags hypervisor

Match host *.example.com localuser dba
  User dba
  IdentityFile ~/.ssh/id_dba
";

const DEMO_SNIPPETS: &str = "\
[uptime]
command=uptime
description=Server uptime and load

[disk-usage]
command=df -h /
description=Root disk usage

[docker-ps]
command=docker ps --format 'table {{.Names}}\\t{{.Status}}'
description=Running containers

[tail-logs]
command=tail -n 50 /var/log/syslog
description=Last 50 syslog lines

[restart-nginx]
command=sudo systemctl restart nginx
description=Restart nginx service

[deploy]
command=cd /opt/{{app}} && git pull && docker compose pull && docker compose up -d --no-deps {{service:web}}
description=Pull and roll a service

[backup-db]
command=pg_dump -U postgres -Fc {{db:appdb}} | gzip > /backups/{{db:appdb}}-$(date +%F).sql.gz
description=Snapshot a Postgres database

[log-rotate]
command=sudo logrotate -f /etc/logrotate.conf
description=Force a log rotation

[container-prune]
command=docker system df && docker system prune -af --volumes
description=Show disk usage then purge unused images, networks and volumes

[certbot-renew]
command=sudo certbot renew --quiet && sudo systemctl reload nginx
description=Renew Let's Encrypt certificates and reload nginx

[pm2-status]
command=pm2 status
description=Node processes under pm2
interactive=true
";

const DEMO_PROVIDERS: &str = "\
[aws]
token=
alias_prefix=aws
user=ec2-user
profile=production
regions=us-east-1,eu-central-1
ssm=auto
auto_sync=true
vault_role=ssh-client-signer/sign/engineer

[digitalocean:work]
token=dop_v1_demo_work
alias_prefix=do-work
user=deploy
auto_sync=true

[digitalocean:personal]
token=dop_v1_demo_personal
alias_prefix=do-personal
user=root
auto_sync=false

[proxmox]
url=https://192.168.1.10:8006
token=root@pam!demo=xxx
alias_prefix=pve
user=root
vault_role=ssh-client-signer/sign/ops
vault_addr=http://localhost:8200
auto_sync=true

[teleport]
token=
alias_prefix=tp
user=root
auto_sync=false

[netbox]
url=https://netbox.example.com
token=xxx
alias_prefix=nb
filter=status=active&tag=ssh
interface=mgmt0
auto_sync=false
";

/// Generate demo history with timestamps relative to the demo clock.
/// Each entry: (alias, total_connections, spread_days, last_connection_age).
/// The age is in seconds. A host without one takes the next hour of the
/// ladder that starts at the clock. A host whose tunnel started later than
/// that has the start of the tunnel as its last connection.
const DEMO_HISTORY_SPEC: &[(&str, u32, u64, Option<u64>)] = &[
    ("bastion-ams", 247, 300, None),
    ("db-primary", 142, 250, None),
    ("monitoring", 121, 280, None),
    ("gateway-vpn", 31, 300, None),
    ("podman-edge", 18, 60, None),
    ("prod-eu1", 188, 280, None),
    ("prod-eu2", 145, 260, None),
    // Last connected 2 days ago, the day of the newest weekly use that
    // `demo_key_activity` gives the customer key.
    ("customer-jump", 52, 180, Some(2 * DAY_SECS)),
    ("customer-db-1", 24, 120, Some(2 * DAY_SECS + HOUR_SECS)),
    ("legacy-prod", 4, 60, Some(14 * DAY_SECS)),
    ("aws-api-prod", 180, 300, None),
    ("aws-api-staging", 90, 200, None),
    ("aws-worker-eu", 65, 180, None),
    ("aws-batch-us", 160, 300, None),
    ("aws-ml-eu", 25, 80, None),
    // A stale host had its last connection before it left its provider.
    (
        "aws-cache-eu",
        8,
        40,
        Some(DEMO_STALE_AGE_SECS + 3 * DAY_SECS),
    ),
    ("do-work-web-ams", 130, 250, None),
    ("do-work-staging-ams", 76, 180, None),
    ("do-work-worker-ams", 50, 150, None),
    ("do-work-ci-runner", 95, 200, None),
    ("do-personal-blog", 64, 220, None),
    ("do-personal-mail", 38, 200, None),
    ("pve-web-01", 110, 280, None),
    ("pve-web-02", 85, 250, None),
    ("pve-db-01", 70, 200, None),
    ("pve-db-02", 35, 120, None),
    ("pve-redis", 40, 100, None),
    ("pve-mail", 18, 90, None),
    ("pve-monitor", 60, 200, None),
    (
        "pve-backup",
        6,
        120,
        Some(DEMO_STALE_AGE_SECS + 9 * DAY_SECS),
    ),
    ("db-proton", 12, 90, None),
    ("tp-db-1", 22, 120, None),
    ("tp-legacy-1", 5, 60, None),
    ("nb-core-sw01", 9, 150, None),
    ("nb-app-01", 28, 140, None),
];

fn build_demo_history(tunnels: &HashMap<String, TunnelLiveSnapshot>) -> ConnectionHistory {
    let now = crate::demo_flag::now_secs();
    let day: u64 = 86400;
    let hour: u64 = 3600;

    let mut entries = HashMap::new();
    // Generate timestamps with realistic variation: bursts of activity
    // mixed with quiet periods, creating interesting sparkline shapes.
    // Uses a simple LCG (linear congruential generator) for determinism.
    // Hosts without a stated last connection get one hour each, in spec order,
    // so sort-by-recent is deterministic.
    let mut ladder = (0u64..).map(|rung| rung * hour);
    for &(alias, count, spread_days, last_age) in DEMO_HISTORY_SPEC {
        // The connections of a host with a stated age end there.
        let end = now - last_age.unwrap_or_default();
        let mut timestamps = Vec::with_capacity(count as usize);
        // Seed from alias for per-host variation
        let mut rng: u64 = alias.bytes().fold(0u64, |acc, b| {
            acc.wrapping_mul(31).wrapping_add(u64::from(b))
        });
        for i in 0..count {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            // Base spread with jitter: clustered in recent weeks, sparse further back
            let base_days = (u64::from(i + 1) * spread_days) / u64::from(count + 1);
            let jitter_days = (rng >> 33) % (spread_days / 8 + 1);
            let days_ago = base_days.saturating_add(jitter_days).min(spread_days);
            // Working hours with variation
            let work_hour = 7 + (rng >> 40) % 13; // 7..19
            let minute = (rng >> 48) % 60;
            let ts = end.saturating_sub(days_ago * day) + work_hour * hour + minute * 60;
            let ts = ts.min(end);
            timestamps.push(ts);
        }
        timestamps.sort_unstable();
        timestamps.reverse();
        timestamps.dedup();
        let last_age = last_age.or_else(|| ladder.next()).unwrap_or_default();
        // A tunnel start is a connection too.
        let last_age = tunnels
            .get(alias)
            .map_or(last_age, |tunnel| last_age.min(tunnel.uptime_secs));
        let last_connected = now - last_age;
        if let Some(first) = timestamps.first_mut() {
            *first = last_connected;
        }
        entries.insert(
            alias.to_string(),
            crate::history::HistoryEntry {
                alias: alias.to_string(),
                last_connected,
                count,
                timestamps,
            },
        );
    }
    ConnectionHistory::from_entries(entries)
}

fn build_demo_sync_history() -> String {
    let now = crate::demo_flag::now_secs();
    // All synced just now (within last few seconds)
    format!(
        "aws\t{now}\t0\tSynced 6 hosts (2 regions)\n\
         digitalocean\t{now}\t0\tSynced 4 hosts\n\
         proxmox\t{now}\t0\tSynced 8 VMs\n\
         teleport\t{now}\t0\tSynced 2 nodes\n\
         netbox\t{now}\t0\tSynced 2 devices and VMs",
    )
}

fn build_demo_container_cache() -> String {
    let now = crate::demo_flag::now_secs();
    let ts1 = now - 1200;
    let ts2 = now - 900;
    let ts3 = now - 600;
    let ts4 = now - 1500;
    let ts5 = now - 1000;
    let ts6 = now - 800;
    let ts7 = now - 1100;
    let ts8 = now - 700;
    let ts9 = now - 240;
    let ts10 = now - 180;
    let ts11 = now - 420;
    let ts12 = now - 150;
    let ts13 = now - 540;
    let ts14 = now - 210;
    let ts15 = now - 660;
    // The `podman-edge` row is the only podman host in the demo. Key
    // shape differences vs the docker hosts:
    //   - runtime: "Podman", engine_version 5.x
    //   - Status is empty (podman emits no "Up Xd" / "Exited (N)" text)
    //   - Image uses the docker.io/library/ registry-prefixed form
    //   - One stopped container with non-zero exit driven by the
    //     inspect cache (not the Status string) so the state glyph
    //     warning path exercises the podman fallback in render_row.
    format!(
        r#"{{"alias":"bastion-ams","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"f1a2b3c4d5e6","Names":"nginx-proxy","Image":"nginx:1.25-alpine","State":"running","Status":"Up 12 days","Ports":"0.0.0.0:80->80/tcp, 0.0.0.0:443->443/tcp"}},{{"ID":"a2b3c4d5e6f7","Names":"app-backend","Image":"myapp:v2.14.1","State":"running","Status":"Up 12 days","Ports":"127.0.0.1:8080->8080/tcp"}},{{"ID":"b3c4d5e6f7a8","Names":"redis","Image":"redis:7-alpine","State":"running","Status":"Up 12 days","Ports":"127.0.0.1:6379->6379/tcp"}},{{"ID":"c4d5e6f7a8b9","Names":"postgres","Image":"postgres:16-alpine","State":"running","Status":"Up 12 days","Ports":"127.0.0.1:5432->5432/tcp"}},{{"ID":"d5e6f7a8b9c0","Names":"prometheus","Image":"prom/prometheus:v2.48","State":"running","Status":"Up 5 days","Ports":"127.0.0.1:9090->9090/tcp"}},{{"ID":"e6f7a8b9c0d1","Names":"grafana","Image":"grafana/grafana:10.2","State":"running","Status":"Up 5 days","Ports":"127.0.0.1:3000->3000/tcp"}},{{"ID":"f7a8b9c0d1e2","Names":"certbot","Image":"certbot/certbot:v2.7","State":"exited","Status":"Exited (0) 2 days ago","Ports":""}}]}}
{{"alias":"db-primary","timestamp":{},"runtime":"Docker","engine_version":"24.0.7","containers":[{{"ID":"a8b9c0d1e2f3","Names":"postgres-primary","Image":"postgres:16-alpine","State":"running","Status":"Up 30 days","Ports":"127.0.0.1:5432->5432/tcp"}},{{"ID":"b9c0d1e2f3a4","Names":"pgbouncer","Image":"pgbouncer:1.21","State":"running","Status":"Up 30 days","Ports":"127.0.0.1:6432->6432/tcp"}},{{"ID":"c0d1e2f3a4b5","Names":"pg-exporter","Image":"prometheuscommunity/postgres-exporter:0.15","State":"running","Status":"Up 30 days","Ports":"127.0.0.1:9187->9187/tcp"}}]}}
{{"alias":"do-work-web-ams","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"d1e2f3a4b5c6","Names":"nginx","Image":"nginx:1.25","State":"running","Status":"Up 8 days","Ports":"0.0.0.0:80->80/tcp, 0.0.0.0:443->443/tcp"}},{{"ID":"e2f3a4b5c6d7","Names":"app","Image":"myapp:3.2.1","State":"running","Status":"Up 8 days","Ports":"8080/tcp"}},{{"ID":"f3a4b5c6d7e8","Names":"worker","Image":"myapp:3.2.1","State":"running","Status":"Up 8 days","Ports":""}},{{"ID":"a4b5c6d7e8f9","Names":"redis","Image":"redis:7-alpine","State":"running","Status":"Up 8 days","Ports":"6379/tcp"}},{{"ID":"b5c6d7e8f9a0","Names":"sidekiq","Image":"myapp:3.2.1","State":"exited","Status":"Exited (1) 3 hours ago","Ports":""}}]}}
{{"alias":"pve-web-01","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"c6d7e8f9a0b1","Names":"nginx","Image":"nginx:1.25","State":"running","Status":"Up 20 days","Ports":"0.0.0.0:80->80/tcp, 0.0.0.0:443->443/tcp"}},{{"ID":"d7e8f9a0b1c2","Names":"webapp","Image":"internal/webapp:1.8.3","State":"running","Status":"Up 20 days","Ports":"127.0.0.1:3000->3000/tcp"}},{{"ID":"e8f9a0b1c2d3","Names":"celery","Image":"internal/webapp:1.8.3","State":"running","Status":"Up 20 days","Ports":""}}]}}
{{"alias":"aws-api-staging","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"f9a0b1c2d3e4","Names":"api","Image":"myteam/api:v4.1.0-rc2","State":"running","Status":"Up 2 days","Ports":"0.0.0.0:8080->8080/tcp"}},{{"ID":"a0b1c2d3e4f5","Names":"nginx","Image":"nginx:1.25-alpine","State":"running","Status":"Up 2 days","Ports":"0.0.0.0:443->443/tcp"}},{{"ID":"b1c2d3e4f5a6","Names":"datadog-agent","Image":"datadog/agent:7","State":"running","Status":"Up 2 days","Ports":""}},{{"ID":"c2d3e4f5a6b7","Names":"redis","Image":"redis:7-alpine","State":"running","Status":"Up 2 days","Ports":"127.0.0.1:6379->6379/tcp"}}]}}
{{"alias":"aws-batch-us","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"d3e4f5a6b7c8","Names":"scheduler","Image":"myteam/batch:2.9.0","State":"running","Status":"Up 14 days","Ports":"127.0.0.1:8080->8080/tcp"}},{{"ID":"e4f5a6b7c8d9","Names":"worker-1","Image":"myteam/batch:2.9.0","State":"running","Status":"Up 14 days","Ports":""}},{{"ID":"f5a6b7c8d9e0","Names":"worker-2","Image":"myteam/batch:2.9.0","State":"running","Status":"Up 14 days","Ports":""}},{{"ID":"a6b7c8d9e0f1","Names":"rabbitmq","Image":"rabbitmq:3.13-management","State":"running","Status":"Up 14 days","Ports":"127.0.0.1:5672->5672/tcp, 127.0.0.1:15672->15672/tcp"}},{{"ID":"b7c8d9e0f1a2","Names":"flower","Image":"mher/flower:2.0","State":"running","Status":"Up 14 days","Ports":"127.0.0.1:5555->5555/tcp"}}]}}
{{"alias":"gateway-vpn","timestamp":{},"runtime":"Docker","containers":[{{"ID":"c8d9e0f1a2b3","Names":"wireguard","Image":"linuxserver/wireguard:1.0","State":"running","Status":"Up 45 days","Ports":"0.0.0.0:51820->51820/udp"}},{{"ID":"d9e0f1a2b3c4","Names":"pihole","Image":"pihole/pihole:2024.07","State":"running","Status":"Up 45 days","Ports":"0.0.0.0:53->53/tcp, 0.0.0.0:53->53/udp, 127.0.0.1:8080->80/tcp"}},{{"ID":"e0f1a2b3c4d5","Names":"unbound","Image":"mvance/unbound:1.20","State":"running","Status":"Up 45 days","Ports":"127.0.0.1:5335->5335/tcp"}}]}}
{{"alias":"podman-edge","timestamp":{},"runtime":"Podman","engine_version":"5.8.2","containers":[{{"ID":"a1b2c3d4e5f6","Names":"caddy","Image":"docker.io/library/caddy:2.8-alpine","State":"running","Status":"","Ports":"443->443/tcp"}},{{"ID":"b2c3d4e5f6a7","Names":"podman-api","Image":"docker.io/library/python:3.13-slim","State":"running","Status":"","Ports":"127.0.0.1:8000->8000/tcp"}},{{"ID":"c3d4e5f6a7b8","Names":"valkey","Image":"docker.io/valkey/valkey:8-alpine","State":"running","Status":"","Ports":"127.0.0.1:6379->6379/tcp"}},{{"ID":"d4e5f6a7b8c9","Names":"loki","Image":"docker.io/grafana/loki:3.2","State":"exited","Status":"","Ports":""}}]}}
{{"alias":"monitoring","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"2b8d4f0c6e31","Names":"grafana","Image":"grafana/grafana:10.2","State":"running","Status":"Up 18 days","Ports":"127.0.0.1:3000->3000/tcp"}}]}}
{{"alias":"prod-eu2","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"6f2b8d4a0c75","Names":"api","Image":"myteam/api:v4.0.3","State":"restarting","Status":"Restarting (1) 12 seconds ago","Ports":""}}]}}
{{"alias":"aws-ml-eu","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"4b0d6f2c8efd","Names":"api","Image":"myteam/ml-api:1.4.0","State":"running","Status":"Up 3 days","Ports":"127.0.0.1:8888->8888/tcp"}},{{"ID":"5c1e7a3d9f0e","Names":"worker","Image":"myteam/ml-api:1.4.0","State":"paused","Status":"Up 3 days (Paused)","Ports":""}}]}}
{{"alias":"do-work-worker-ams","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"1c7e3a9d5f6e","Names":"worker","Image":"myapp:3.2.1","State":"running","Status":"Up 8 days","Ports":""}}]}}
{{"alias":"do-personal-blog","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"4f0b6d2a8c9b","Names":"ghost","Image":"ghost:5.87","State":"running","Status":"Up 52 days","Ports":"127.0.0.1:2368->2368/tcp"}},{{"ID":"5a1c7e3b9dac","Names":"certbot","Image":"certbot/certbot:v2.7","State":"exited","Status":"Exited (0) 2 days ago","Ports":""}}]}}
{{"alias":"pve-db-02","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"2c9e5a1b7d33","Names":"postgres","Image":"postgres:16-alpine","State":"running","Status":"Up 5 days","Ports":"127.0.0.1:5432->5432/tcp"}}]}}
{{"alias":"pve-redis","timestamp":{},"runtime":"Docker","engine_version":"25.0.3","containers":[{{"ID":"4e1a7c3d9f55","Names":"redis","Image":"redis:7-alpine","State":"running","Status":"Up 73 days","Ports":"127.0.0.1:6379->6379/tcp"}}]}}"#,
        ts1, ts2, ts3, ts4, ts5, ts6, ts7, ts8, ts9, ts10, ts11, ts12, ts13, ts14, ts15,
    )
}

/// Failed health checks in a row on the unhealthy demo container. Docker
/// calls a container unhealthy after three by default.
const DEMO_FAILING_STREAK: u32 = 3;

const HOUR_SECS: u64 = 3_600;
const DAY_SECS: u64 = 86_400;

/// Time between the creation and the start of a demo container. Docker needs
/// a moment to set up the network and the mounts.
const CREATE_TO_START_SECS: u64 = 5;

/// Uptime or time since the stop of the podman containers, whose listing has
/// no Status text.
const DEMO_PODMAN_AGES: &[(&str, u64)] = &[
    ("caddy", 26 * DAY_SECS),
    ("podman-api", 26 * DAY_SECS),
    ("valkey", 26 * DAY_SECS),
    ("loki", 4 * DAY_SECS),
];

/// Time the web certificate has left when certbot checks it. Certbot renews
/// at 30 days.
const DEMO_CERT_LEFT_SECS: u64 = 66 * DAY_SECS;

/// How long ago the hosts marked stale in the demo config left their
/// provider.
const DEMO_STALE_AGE_SECS: u64 = 406 * DAY_SECS;

/// How long a stopped demo container ran before it stopped.
fn demo_run_secs(name: &str) -> u64 {
    match name {
        // Checks the certificates once and ends.
        "certbot" => 42,
        "sidekiq" => 31 * HOUR_SECS,
        "loki" => 9 * DAY_SECS,
        // Three connection attempts, then it gives up.
        _ => 9,
    }
}

/// When a demo container was created, started and stopped, in seconds since
/// the epoch.
struct ContainerDates {
    created: u64,
    started: u64,
    finished: Option<u64>,
}

/// The dates that belong to the age of `c`, from its listing or from
/// `DEMO_PODMAN_AGES`. They count back from the demo clock.
fn demo_container_dates(c: &containers::ContainerInfo, running: bool) -> ContainerDates {
    let podman_age = || {
        DEMO_PODMAN_AGES
            .iter()
            .find(|(name, _)| *name == c.names)
            .map(|(_, age)| *age)
    };
    let age = status_age_secs(&c.status)
        .or_else(podman_age)
        .unwrap_or_default();
    let since = crate::demo_flag::now_secs() - age;
    let (started, finished) = if running {
        (since, None)
    } else {
        (since - demo_run_secs(&c.names), Some(since))
    };
    ContainerDates {
        created: started - CREATE_TO_START_SECS,
        started,
        finished,
    }
}

/// The age in a listing Status such as `Up 12 days`, `Up 3 days (Paused)` or
/// `Exited (0) 2 days ago`. `None` when the text holds none.
fn status_age_secs(status: &str) -> Option<u64> {
    let age = status
        .strip_prefix("Up ")
        .or_else(|| status.split_once(") ").map(|(_, age)| age))?;
    let mut words = age.split_whitespace();
    let count: u64 = words.next()?.parse().ok()?;
    let unit = match words.next()? {
        "seconds" => 1,
        "hours" => HOUR_SECS,
        "days" => DAY_SECS,
        _ => return None,
    };
    Some(count * unit)
}

/// Fill the inspect and log caches for every container in the demo cache, so
/// the panel is complete without a call over SSH.
///
/// Each container gets the profile of its name, with the compose project of
/// that service where it has one. A stack restart then groups only related
/// containers.
fn seed_demo_inspect_cache(app: &mut App) {
    use crate::app::{InspectCacheEntry, LogsCacheEntry};
    use crate::containers::{ContainerInspect, NetworkInfo};
    use crate::mcp::format_iso8601_utc;

    let now = crate::demo_flag::now_secs();
    let aliases: Vec<(String, Vec<crate::containers::ContainerInfo>)> = app
        .container_state
        .cache()
        .iter()
        .map(|(a, e)| (a.clone(), e.containers.clone()))
        .collect();
    for (alias, containers) in aliases {
        for c in containers {
            // A paused container keeps its process, so its inspect data reads
            // like that of a running one.
            let running = matches!(c.state.as_str(), "running" | "paused");
            let dates = demo_container_dates(&c, running);
            let profile = container_demo_profile(&c.names);
            let optional_str = |s: &'static str| {
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_string())
                }
            };
            // Synthetic deterministic PID derived from the container id so
            // the panel shows different numbers per row.
            let synthetic_pid =
                c.id.bytes()
                    .fold(2000u32, |acc, b| acc.wrapping_add(b as u32 * 7));
            // The demo deliberately surfaces a restart loop on
            // `app-backend` (bastion-ams) and an OOM kill on `sidekiq`
            // (do-work-web-ams) so the host detail panel's ATTENTION card
            // demonstrates inspect-aggregate signals.
            let demo_oom_killed = c.names == "sidekiq";
            // One database reports a failing health check, so the demo shows
            // the unhealthy state beside the healthy ones.
            let demo_unhealthy = alias == "pve-db-02" && c.names == "postgres";
            let demo_restart_count = match c.names.as_str() {
                "app-backend" => 14u32,
                _ if running => 0,
                _ => 2,
            };
            // The `loki` container on the podman-edge host is exited
            // with code 137 (SIGKILL / OOM) so the state-glyph fallback
            // path warns even though podman emits an empty Status.
            // `certbot` ends cleanly after each renewal check.
            let demo_exit_code = match c.names.as_str() {
                _ if running => 0,
                "certbot" => 0,
                "loki" => 137,
                _ => 1,
            };
            let inspect = ContainerInspect {
                exit_code: demo_exit_code,
                oom_killed: demo_oom_killed,
                // A running container has no stop date.
                started_at: format_iso8601_utc(dates.started),
                finished_at: dates.finished.map(format_iso8601_utc).unwrap_or_default(),
                created_at: format_iso8601_utc(dates.created),
                health: if running && profile.has_healthcheck {
                    let health = if demo_unhealthy {
                        "unhealthy"
                    } else {
                        "healthy"
                    };
                    Some(health.to_string())
                } else {
                    None
                },
                restart_count: demo_restart_count,
                command: Some(vec!["/usr/local/bin/entrypoint".to_string()]),
                entrypoint: None,
                env_count: profile.env_count,
                mount_count: profile.mounts.len(),
                // Synthetic network name. The compose-network convention
                // follows `<project>_default`, so reuse the per-container
                // project name to keep the panel coherent.
                networks: vec![NetworkInfo {
                    name: format!(
                        "{}_default",
                        profile
                            .compose_project
                            .as_deref()
                            .unwrap_or(&alias)
                            .replace(['-', '.'], "_")
                    ),
                    ip_address: "172.18.0.5".to_string(),
                }],
                image_digest: Some(synthetic_digest(&c.id)),
                restart_policy: if running {
                    Some("unless-stopped".to_string())
                } else {
                    Some("on-failure".to_string())
                },
                user: Some(profile.user.to_string()),
                privileged: profile.privileged,
                readonly_rootfs: false,
                apparmor_profile: Some("docker-default".to_string()),
                seccomp_profile: Some("default".to_string()),
                cap_add: profile.cap_add.iter().map(|s| s.to_string()).collect(),
                cap_drop: profile.cap_drop.iter().map(|s| s.to_string()).collect(),
                mounts: profile.mounts,
                compose_project: profile.compose_project.clone(),
                compose_service: Some(c.names.clone()),
                pid: if running { Some(synthetic_pid) } else { None },
                stop_signal: None,
                stop_timeout: None,
                image_version: optional_str(profile.image_version),
                image_revision: optional_str(profile.image_revision),
                image_source: optional_str(profile.image_source),
                working_dir: optional_str(profile.working_dir),
                hostname: Some(c.id[..12.min(c.id.len())].to_string()),
                memory_limit: profile.memory_mb.map(|mb| mb * 1024 * 1024),
                cpu_limit_nanos: profile.cpu_cores.map(|c| (c * 1e9) as u64),
                pids_limit: profile.pids_limit,
                log_driver: Some("json-file".to_string()),
                network_mode: Some("bridge".to_string()),
                health_test: if profile.has_healthcheck {
                    Some(vec![
                        "CMD-SHELL".to_string(),
                        "curl -fs http://localhost/healthz || exit 1".to_string(),
                    ])
                } else {
                    None
                },
                health_interval_ns: if profile.has_healthcheck {
                    Some(30_000_000_000)
                } else {
                    None
                },
                health_failing_streak: if demo_unhealthy {
                    Some(DEMO_FAILING_STREAK)
                } else if profile.has_healthcheck {
                    Some(0)
                } else {
                    None
                },
            };
            app.containers_overview.inspect_cache_mut().entries.insert(
                c.id.clone(),
                InspectCacheEntry {
                    timestamp: now,
                    result: Ok(inspect),
                },
            );
            // A killed container has no time to log a shutdown, so its log
            // stops after its normal output.
            let mut log_lines = if c.state == "restarting" {
                container_crash_logs()
            } else {
                container_demo_logs(&c.names, &dates)
            };
            if demo_oom_killed {
                log_lines.extend(memory_pressure_logs());
            }
            app.containers_overview.logs_cache_mut().entries.insert(
                c.id.clone(),
                LogsCacheEntry {
                    timestamp: now,
                    result: Ok(log_lines),
                },
            );
        }
    }
}

/// Log lines of a container that keeps restarting. They end on the failure
/// that stops it.
fn container_crash_logs() -> Vec<String> {
    [
        "[INFO] connected to redis at cache:6379",
        "[INFO] connecting to postgres at db-primary:5432",
        "[ERROR] postgres at db-primary:5432: connection refused (attempt 1 of 3)",
        "[ERROR] postgres at db-primary:5432: connection refused (attempt 2 of 3)",
        "[ERROR] postgres at db-primary:5432: connection refused (attempt 3 of 3)",
        "[FATAL] no database connection, process exited code=1",
    ]
    .map(str::to_string)
    .to_vec()
}

/// The last lines a worker logs before the kernel kills it for its memory
/// use. The task that runs at that moment has no result.
fn memory_pressure_logs() -> [String; 4] {
    [
        r#"level=warn msg="memory use is high" rss=212MB limit=256MB"#,
        "task=report.build id=c7d4 queue=default state=running",
        r#"level=warn msg="memory use is high" rss=239MB limit=256MB"#,
        r#"level=warn msg="memory use is high" rss=254MB limit=256MB"#,
    ]
    .map(str::to_string)
}

/// The place of a log line in the life of its container.
enum LogAt {
    /// Seconds after the start.
    Boot(u64),
    /// Seconds before the stop or before the demo clock when it still runs.
    Tail(u64),
}

impl LogAt {
    fn secs(&self, dates: &ContainerDates) -> u64 {
        match self {
            Self::Boot(after) => dates.started + after,
            Self::Tail(before) => {
                dates.finished.unwrap_or_else(crate::demo_flag::now_secs) - before
            }
        }
    }
}

/// Fill the time marks of a log line. Each program writes its own format:
/// `{iso}`, `{date}`, `{time}`, `{clf}` for web servers, `{long}` for Redis
/// and `{syslog}`, which has no year.
fn dated_log_line(line: &str, secs: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let iso = crate::mcp::format_iso8601_utc(secs);
    let (date, time) = iso
        .trim_end_matches('Z')
        .split_once('T')
        .unwrap_or_default();
    let mut parts = date.split('-');
    let mut next = || parts.next().unwrap_or_default();
    let (year, month, day) = (next(), next(), next());
    let month = month
        .parse::<usize>()
        .ok()
        .and_then(|m| MONTHS.get(m.checked_sub(1)?))
        .unwrap_or(&"");
    line.replace("{iso}", &iso)
        .replace("{date}", date)
        .replace("{time}", time)
        .replace("{clf}", &format!("{day}/{month}/{year}:{time}"))
        .replace("{long}", &format!("{day} {month} {year}"))
        .replace(
            "{syslog}",
            &format!("{month} {:>2}", day.trim_start_matches('0')),
        )
}

/// Log lines of a demo container, oldest first. The text follows the service
/// name and the times follow the dates of the container.
fn container_demo_logs(name: &str, dates: &ContainerDates) -> Vec<String> {
    use LogAt::{Boot, Tail};
    let at = |when: LogAt, line: &str| dated_log_line(line, when.secs(dates));
    let stem = name
        .rsplit_once('-')
        .filter(|(_, n)| n.chars().all(|c| c.is_ascii_digit()))
        .map(|(s, _)| s)
        .unwrap_or(name);
    match stem {
        "nginx" | "nginx-proxy" => vec![
            at(
                Boot(12),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
            at(
                Boot(42),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
            at(
                Boot(61),
                r#"203.0.113.42 - - [{clf} +0000] "GET / HTTP/1.1" 200 4218"#,
            ),
            at(
                Boot(61),
                r#"203.0.113.42 - - [{clf} +0000] "GET /assets/main.css HTTP/1.1" 200 8421"#,
            ),
            at(
                Boot(61),
                r#"203.0.113.42 - - [{clf} +0000] "GET /assets/main.js HTTP/1.1" 200 124816"#,
            ),
            at(
                Boot(72),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
            at(
                Tail(190),
                r#"198.51.100.7 - - [{clf} +0000] "POST /api/v1/login HTTP/1.1" 200 187"#,
            ),
            at(
                Tail(189),
                r#"198.51.100.7 - - [{clf} +0000] "GET /api/v1/users HTTP/1.1" 200 2147"#,
            ),
            at(
                Tail(183),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
            at(
                Tail(159),
                r#"198.51.100.7 - - [{clf} +0000] "GET /api/v1/orders HTTP/1.1" 200 8124"#,
            ),
            at(
                Tail(93),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
            at(
                Tail(51),
                r#"172.18.0.5 - - [{clf} +0000] "GET /api/v1/users HTTP/1.1" 200 2147"#,
            ),
            at(
                Tail(32),
                r#"172.18.0.5 - - [{clf} +0000] "POST /api/v1/login HTTP/1.1" 200 187"#,
            ),
            at(
                Tail(20),
                r#"172.18.0.5 - - [{clf} +0000] "GET /assets/main.js HTTP/1.1" 304 0"#,
            ),
            at(
                Tail(3),
                r#"172.18.0.5 - - [{clf} +0000] "GET /healthz HTTP/1.1" 200 2"#,
            ),
        ],
        "certbot" => vec![
            "Cert not yet due for renewal".to_string(),
            "The following certificates are not due for renewal yet:".to_string(),
            dated_log_line(
                "  /etc/letsencrypt/live/example.com/fullchain.pem expires on {date}",
                dates.started + DEMO_CERT_LEFT_SECS,
            ),
            "No renewals were attempted.".to_string(),
            "Renewal check complete, exiting".to_string(),
        ],
        "ghost" => vec![
            at(
                Boot(2),
                "[{date} {time}] INFO Ghost is running in production...",
            ),
            at(
                Boot(2),
                "[{date} {time}] INFO Your site is now available on https://blog.example.com/",
            ),
            at(
                Boot(3),
                "[{date} {time}] INFO Database is in a ready state.",
            ),
            at(Boot(4), "[{date} {time}] INFO Ghost booted in 2.314s"),
            at(Tail(312), r#"[{date} {time}] INFO "GET /" 200 38ms"#),
            at(
                Tail(311),
                r#"[{date} {time}] INFO "GET /assets/built/screen.css" 200 4ms"#,
            ),
            at(Tail(107), r#"[{date} {time}] INFO "GET /rss/" 200 21ms"#),
            at(Tail(24), r#"[{date} {time}] INFO "GET /about/" 200 27ms"#),
        ],
        "app-backend" | "app" | "webapp" | "api" => vec![
            "[INFO] worker booted, listening on 0.0.0.0:8080".to_string(),
            "[INFO] connected to postgres at db-primary:5432".to_string(),
            "[INFO] connected to redis at cache:6379".to_string(),
            "[INFO] migrations complete (schema v42)".to_string(),
            r#"[INFO] request_id=4f30 method=GET path=/healthz status=200 duration=1ms"#
                .to_string(),
            r#"[INFO] request_id=4f31 method=GET path=/api/users/42 status=200 duration=12ms"#
                .to_string(),
            r#"[INFO] request_id=4f32 method=GET path=/api/orders status=200 duration=38ms"#
                .to_string(),
            r#"[WARN] request_id=4f33 method=GET path=/api/orders/9999 status=404 duration=4ms"#
                .to_string(),
            r#"[INFO] request_id=4f34 method=POST path=/api/login status=200 duration=22ms"#
                .to_string(),
            r#"[INFO] request_id=4f35 method=GET path=/api/dashboard status=200 duration=64ms"#
                .to_string(),
            r#"[INFO] request_id=4f36 method=GET path=/api/healthz status=200 duration=1ms"#
                .to_string(),
            r#"[INFO] request_id=4f3a method=GET path=/healthz status=200 duration=2ms"#
                .to_string(),
            r#"[INFO] request_id=4f3b method=POST path=/api/users status=201 duration=18ms"#
                .to_string(),
            r#"[INFO] request_id=4f3c method=GET path=/api/orders status=200 duration=42ms"#
                .to_string(),
            r#"[INFO] request_id=4f3d method=GET path=/api/healthz status=200 duration=1ms"#
                .to_string(),
        ],
        "worker" | "celery" | "sidekiq" | "scheduler" | "flower" => vec![
            r#"task=email.send id=8b2c queue=default state=running"#.to_string(),
            r#"task=email.send id=8b2c queue=default state=success duration=312ms"#.to_string(),
            r#"task=billing.charge id=4a91 queue=default state=running"#.to_string(),
            r#"task=billing.charge id=4a91 queue=default state=success duration=518ms"#.to_string(),
            r#"task=metrics.flush id=ff10 queue=metrics state=success duration=4ms"#.to_string(),
        ],
        "redis" => vec![
            at(
                Boot(1),
                "1:M {long} {time}.123 * Ready to accept connections",
            ),
            at(
                Tail(1_126),
                "1:M {long} {time}.881 * 1 changes in 3600 seconds. Saving...",
            ),
            at(
                Tail(1_126),
                "1:M {long} {time}.882 * Background saving started by pid 39",
            ),
            at(Tail(1_126), "39:C {long} {time}.911 * DB saved on disk"),
            at(
                Tail(1_126),
                "1:M {long} {time}.982 * Background saving terminated with success",
            ),
        ],
        "postgres" | "postgres-primary" => vec![
            at(
                Boot(14),
                "{date} {time}.121 UTC [1] LOG:  starting PostgreSQL 16.4",
            ),
            at(
                Boot(14),
                "{date} {time}.245 UTC [1] LOG:  listening on IPv4 address \"0.0.0.0\"",
            ),
            at(
                Boot(14),
                "{date} {time}.512 UTC [42] LOG:  database system is ready to accept connections",
            ),
            at(
                Tail(162),
                "{date} {time}.114 UTC [89] LOG:  checkpoint starting: time",
            ),
            at(
                Tail(161),
                "{date} {time}.882 UTC [89] LOG:  checkpoint complete: wrote 12 buffers",
            ),
        ],
        "pgbouncer" => vec![
            at(
                Boot(0),
                "{date} {time}.001 UTC [1] LOG kernel file descriptor limit: 1048576",
            ),
            at(
                Boot(0),
                "{date} {time}.018 UTC [1] LOG listening on 0.0.0.0:6432",
            ),
            at(
                Tail(70),
                "{date} {time}.219 UTC [1] LOG C-0xc12: db=app login attempt: user=app db=app",
            ),
            at(
                Tail(70),
                "{date} {time}.221 UTC [1] LOG C-0xc12: db=app closing because: client close request",
            ),
            at(
                Tail(24),
                "{date} {time}.001 UTC [1] LOG stats: 12 xacts/s, 24 queries/s, in 14kB out 38kB",
            ),
        ],
        "prometheus" => vec![
            at(
                Boot(14),
                r#"ts={iso} level=info caller=main.go:451 msg="Starting Prometheus""#,
            ),
            at(
                Boot(14),
                r#"ts={iso} level=info caller=web.go:526 msg="Start listening for connections" address=0.0.0.0:9090"#,
            ),
            at(
                Boot(15),
                r#"ts={iso} level=info caller=head.go:651 msg="Replaying on-disk memory mappable chunks if any""#,
            ),
            at(
                Boot(17),
                r#"ts={iso} level=info caller=main.go:1136 msg="Server is ready to receive web requests""#,
            ),
            at(
                Tail(3_580),
                r#"ts={iso} level=info caller=compact.go:518 msg="write block" duration=42ms"#,
            ),
        ],
        "grafana" => vec![
            at(
                Boot(14),
                r#"logger=server t={iso} level=info msg="Starting Grafana" version=11.3.0"#,
            ),
            at(
                Boot(14),
                r#"logger=migrator t={iso} level=info msg="migrations completed""#,
            ),
            at(
                Boot(15),
                r#"logger=http.server t={iso} level=info msg="HTTP Server Listen" address=0.0.0.0:3000"#,
            ),
            at(
                Tail(76),
                r#"logger=context t={iso} level=info msg="Request completed" method=GET path=/api/health status=200"#,
            ),
            at(
                Tail(16),
                r#"logger=context t={iso} level=info msg="Request completed" method=GET path=/api/health status=200"#,
            ),
        ],
        "rabbitmq" => vec![
            at(
                Boot(0),
                "{date} {time}.001 [info] <0.42.0> Server startup complete",
            ),
            at(
                Boot(0),
                "{date} {time}.018 [info] <0.42.0> Listening on 0.0.0.0:5672 amqp",
            ),
            at(
                Tail(255),
                "{date} {time}.882 [info] <0.91.0> connection accepted from 172.18.0.5:54321",
            ),
            at(
                Tail(255),
                "{date} {time}.901 [info] <0.91.0> connection accepted: user=app vhost=/",
            ),
            at(
                Tail(254),
                "{date} {time}.001 [info] <0.91.0> consumer handed off to channel 1",
            ),
        ],
        "datadog-agent" => vec![
            at(
                Boot(0),
                "{date} {time} UTC | CORE | INFO | running on platform: linux",
            ),
            at(
                Boot(1),
                "{date} {time} UTC | CORE | INFO | hostname configured to ip-10-30-0-6",
            ),
            at(
                Tail(70),
                "{date} {time} UTC | CORE | INFO | Sent series. payload_size=12834 bytes",
            ),
            at(
                Tail(40),
                "{date} {time} UTC | CORE | INFO | Sent metadata payload",
            ),
            at(
                Tail(10),
                "{date} {time} UTC | CORE | INFO | Sent series. payload_size=11240 bytes",
            ),
        ],
        "wireguard" => vec![
            "[#] iptables-restore -n".to_string(),
            "[#] wg setconf wg0 /dev/fd/63".to_string(),
            "[#] ip -4 address add 10.13.13.1/24 dev wg0".to_string(),
            "[#] ip link set mtu 1420 up dev wg0".to_string(),
            "Successfully connected to WireGuard interface wg0".to_string(),
        ],
        "pihole" | "unbound" => vec![
            at(Boot(1), "{syslog} {time} dnsmasq[1]: started, version 2.90"),
            at(
                Boot(1),
                "{syslog} {time} dnsmasq[1]: read /etc/hosts - 6 addresses",
            ),
            at(
                Tail(18),
                "{syslog} {time} dnsmasq[1]: query[A] api.example.com from 192.168.1.42",
            ),
            at(
                Tail(18),
                "{syslog} {time} dnsmasq[1]: forwarded api.example.com to 1.1.1.1",
            ),
            at(
                Tail(18),
                "{syslog} {time} dnsmasq[1]: reply api.example.com is 203.0.113.42",
            ),
        ],
        "pg-exporter" => vec![
            at(
                Boot(0),
                r#"ts={iso} caller=main.go:155 level=info msg="Starting postgres_exporter""#,
            ),
            at(
                Boot(1),
                r#"ts={iso} caller=server.go:33 level=info msg="Listening on" address=0.0.0.0:9187"#,
            ),
            at(
                Boot(60),
                r#"ts={iso} caller=postgres_exporter.go:1672 level=info msg="Established new database connection""#,
            ),
            at(
                Tail(37),
                r#"ts={iso} caller=postgres_exporter.go:1789 level=info msg="Scrape complete" duration=42ms"#,
            ),
            at(
                Tail(7),
                r#"ts={iso} caller=postgres_exporter.go:1789 level=info msg="Scrape complete" duration=38ms"#,
            ),
        ],
        _ => vec![
            "service started".to_string(),
            "ready to accept work".to_string(),
            "tick: heartbeat ok".to_string(),
            "tick: heartbeat ok".to_string(),
            "tick: heartbeat ok".to_string(),
        ],
    }
}

/// Per-container demo profile. Bound to the container's name so a
/// nginx instance always renders with `/etc/letsencrypt`, postgres
/// with `/var/lib/postgresql/data` and so on. Stack-grouping uses
/// `compose_project`; containers that share a project on the same
/// host get cycled together by the stack-restart confirm.
struct ContainerDemoProfile {
    compose_project: Option<String>,
    user: &'static str,
    privileged: bool,
    cap_add: &'static [&'static str],
    cap_drop: &'static [&'static str],
    mounts: Vec<crate::containers::MountInfo>,
    env_count: usize,
    image_version: &'static str,
    image_revision: &'static str,
    image_source: &'static str,
    working_dir: &'static str,
    memory_mb: Option<u64>,
    cpu_cores: Option<f64>,
    pids_limit: Option<i64>,
    has_healthcheck: bool,
}

fn container_demo_profile(name: &str) -> ContainerDemoProfile {
    use crate::containers::MountInfo;
    let bind = |source: &str, dest: &str, read_only: bool| MountInfo {
        source: source.to_string(),
        destination: dest.to_string(),
        read_only,
    };
    let volume = |volume_name: &str, dest: &str, read_only: bool| MountInfo {
        source: volume_name.to_string(),
        destination: dest.to_string(),
        read_only,
    };

    // Match on the container's compose-service name (the `Names` field
    // on `docker ps` JSON), trimming any compose-style numeric suffix
    // so `worker-1` and `worker-2` share a profile.
    let stem = name
        .rsplit_once('-')
        .filter(|(_, n)| n.chars().all(|c| c.is_ascii_digit()))
        .map(|(s, _)| s)
        .unwrap_or(name);

    match stem {
        "nginx" | "nginx-proxy" => ContainerDemoProfile {
            compose_project: Some("edge".into()),
            user: "root",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![
                bind("/etc/letsencrypt", "/etc/letsencrypt", false),
                volume("certs", "/etc/nginx/certs", true),
            ],
            env_count: 8,
            image_version: "1.27.3",
            image_revision: "a4f9b22",
            image_source: "github.com/nginxinc/docker-nginx",
            working_dir: "/",
            memory_mb: Some(256),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: true,
        },
        "certbot" => ContainerDemoProfile {
            compose_project: Some("edge".into()),
            user: "root",
            privileged: false,
            cap_add: &[],
            cap_drop: &[],
            mounts: vec![bind("/etc/letsencrypt", "/etc/letsencrypt", false)],
            env_count: 4,
            image_version: "2.11.0",
            image_revision: "5b3f9e1",
            image_source: "github.com/certbot/certbot",
            working_dir: "/etc/letsencrypt",
            memory_mb: None,
            cpu_cores: None,
            pids_limit: None,
            has_healthcheck: false,
        },
        "ghost" => ContainerDemoProfile {
            compose_project: Some("blog".into()),
            user: "node",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![volume("ghost_content", "/var/lib/ghost/content", false)],
            env_count: 5,
            image_version: "5.87.0",
            image_revision: "",
            image_source: "github.com/docker-library/ghost",
            working_dir: "/var/lib/ghost",
            memory_mb: Some(512),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: false,
        },
        "app-backend" | "app" | "webapp" | "api" => ContainerDemoProfile {
            compose_project: Some("app".into()),
            user: "app",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![
                bind("/srv/app/data", "/app/data", false),
                bind("/srv/app/config", "/app/config", true),
            ],
            env_count: 16,
            image_version: "3.2.1",
            image_revision: "8c2a15d",
            image_source: "github.com/acme/app",
            working_dir: "/app",
            memory_mb: Some(512),
            cpu_cores: Some(2.0),
            pids_limit: Some(200),
            has_healthcheck: true,
        },
        "worker" | "celery" | "sidekiq" => ContainerDemoProfile {
            compose_project: Some("app".into()),
            user: "app",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![bind("/srv/app/data", "/app/data", false)],
            env_count: 14,
            image_version: "3.2.1",
            image_revision: "8c2a15d",
            image_source: "github.com/acme/app",
            working_dir: "/app",
            memory_mb: Some(256),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: false,
        },
        "redis" => ContainerDemoProfile {
            compose_project: Some("cache".into()),
            user: "redis",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![volume("redis_data", "/data", false)],
            env_count: 4,
            image_version: "7.4.1",
            image_revision: "f9e2b07",
            image_source: "github.com/redis/docker",
            working_dir: "/data",
            memory_mb: Some(256),
            cpu_cores: Some(0.5),
            pids_limit: Some(100),
            has_healthcheck: true,
        },
        "postgres" | "postgres-primary" => ContainerDemoProfile {
            compose_project: Some("db".into()),
            user: "postgres",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![volume("postgres_data", "/var/lib/postgresql/data", false)],
            env_count: 9,
            image_version: "16.4",
            image_revision: "2d8e7a3",
            image_source: "github.com/docker-library/postgres",
            working_dir: "/var/lib/postgresql",
            memory_mb: Some(1024),
            cpu_cores: Some(2.0),
            pids_limit: Some(200),
            has_healthcheck: true,
        },
        "pgbouncer" => ContainerDemoProfile {
            compose_project: Some("db".into()),
            user: "postgres",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![bind("/etc/pgbouncer", "/etc/pgbouncer", true)],
            env_count: 6,
            image_version: "1.23.1",
            image_revision: "",
            image_source: "github.com/edoburu/docker-pgbouncer",
            working_dir: "/",
            memory_mb: Some(128),
            cpu_cores: Some(0.5),
            pids_limit: Some(50),
            has_healthcheck: false,
        },
        "pg-exporter" => ContainerDemoProfile {
            compose_project: Some("monitoring".into()),
            user: "nobody",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW", "SETUID", "SETGID"],
            mounts: vec![],
            env_count: 3,
            image_version: "0.15.0",
            image_revision: "4a3b8c1",
            image_source: "github.com/prometheus-community/postgres_exporter",
            working_dir: "/",
            memory_mb: None,
            cpu_cores: None,
            pids_limit: None,
            has_healthcheck: false,
        },
        "prometheus" => ContainerDemoProfile {
            compose_project: Some("monitoring".into()),
            user: "nobody",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW", "SETUID", "SETGID"],
            mounts: vec![
                volume("prometheus_data", "/prometheus", false),
                bind("/srv/prometheus", "/etc/prometheus", true),
            ],
            env_count: 5,
            image_version: "2.55.0",
            image_revision: "7e9d3a2",
            image_source: "github.com/prometheus/prometheus",
            working_dir: "/prometheus",
            memory_mb: Some(512),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: true,
        },
        "grafana" => ContainerDemoProfile {
            compose_project: Some("monitoring".into()),
            user: "grafana",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![
                volume("grafana_data", "/var/lib/grafana", false),
                bind("/srv/grafana", "/etc/grafana", true),
            ],
            env_count: 11,
            image_version: "11.3.0",
            image_revision: "9c1f8e4",
            image_source: "github.com/grafana/grafana",
            working_dir: "/usr/share/grafana",
            memory_mb: Some(512),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: true,
        },
        "rabbitmq" => ContainerDemoProfile {
            compose_project: Some("batch".into()),
            user: "rabbitmq",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![volume("rabbitmq_data", "/var/lib/rabbitmq", false)],
            env_count: 7,
            image_version: "4.0.4",
            image_revision: "3b6a9d2",
            image_source: "github.com/docker-library/rabbitmq",
            working_dir: "/",
            memory_mb: Some(1024),
            cpu_cores: Some(1.5),
            pids_limit: Some(200),
            has_healthcheck: true,
        },
        "scheduler" | "flower" | "worker-1" | "worker-2" => ContainerDemoProfile {
            compose_project: Some("batch".into()),
            user: "celery",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![bind("/srv/batch", "/app", true)],
            env_count: 12,
            image_version: "5.4.0",
            image_revision: "8c2a15d",
            image_source: "github.com/celery/celery",
            working_dir: "/app",
            memory_mb: Some(256),
            cpu_cores: Some(1.0),
            pids_limit: Some(100),
            has_healthcheck: false,
        },
        "datadog-agent" => ContainerDemoProfile {
            // Agents run as host-network siblings, not as a compose
            // service. Surfacing no project suppresses the stack
            // restart confirm for the agent (Ctrl-K is refused with
            // a toast), which matches real fleet behaviour.
            compose_project: None,
            user: "root",
            privileged: false,
            cap_add: &["SYS_PTRACE"],
            cap_drop: &[],
            mounts: vec![bind("/var/run/docker.sock", "/var/run/docker.sock", true)],
            env_count: 18,
            image_version: "7.58.0",
            image_revision: "b4f1e3c",
            image_source: "github.com/DataDog/datadog-agent",
            working_dir: "/",
            memory_mb: Some(512),
            cpu_cores: Some(0.5),
            pids_limit: Some(100),
            has_healthcheck: true,
        },
        "wireguard" => ContainerDemoProfile {
            compose_project: Some("vpn".into()),
            user: "root",
            privileged: false,
            cap_add: &["NET_ADMIN", "SYS_MODULE"],
            cap_drop: &[],
            mounts: vec![bind("/srv/wireguard", "/config", false)],
            env_count: 5,
            image_version: "1.0.20210914",
            image_revision: "",
            image_source: "github.com/linuxserver/docker-wireguard",
            working_dir: "/",
            memory_mb: None,
            cpu_cores: None,
            pids_limit: None,
            has_healthcheck: false,
        },
        "pihole" | "unbound" => ContainerDemoProfile {
            compose_project: Some("vpn".into()),
            user: "root",
            privileged: false,
            cap_add: &["NET_ADMIN"],
            cap_drop: &[],
            mounts: vec![bind("/srv/dns", "/etc/pihole", false)],
            env_count: 7,
            image_version: "2024.07.0",
            image_revision: "",
            image_source: "github.com/pi-hole/docker-pi-hole",
            working_dir: "/",
            memory_mb: Some(256),
            cpu_cores: Some(0.5),
            pids_limit: None,
            has_healthcheck: true,
        },
        _ => ContainerDemoProfile {
            compose_project: None,
            user: "root",
            privileged: false,
            cap_add: &[],
            cap_drop: &["NET_RAW"],
            mounts: vec![bind("/srv/data", "/data", false)],
            env_count: 6,
            image_version: "",
            image_revision: "",
            image_source: "",
            working_dir: "/",
            memory_mb: None,
            cpu_cores: None,
            pids_limit: None,
            has_healthcheck: false,
        },
    }
}

/// Deterministic synthetic sha256 digest for a container id. Real
/// `docker inspect` returns the actual content-addressable hash; the
/// demo fakes one so the panel renders a digest line that varies per
/// container instead of repeating a single hardcoded constant.
fn synthetic_digest(container_id: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in container_id.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    let half = format!("{:016x}", hash);
    format!("sha256:{}{}", half, half.chars().rev().collect::<String>())
}

/// Clients for the AI tab: two connected, one found, two not on the machine.
fn demo_ai_clients() -> Vec<crate::mcp_install::ClientState> {
    use crate::mcp_install::{ClientId, ClientState, Connected};
    [
        (ClientId::ClaudeCli, false, Connected::No),
        (ClientId::Codex, true, Connected::Yes),
        (ClientId::VsCode, true, Connected::No),
        (ClientId::ClaudeDesktop, false, Connected::No),
        (ClientId::Cursor, true, Connected::Yes),
    ]
    .into_iter()
    .map(|(id, found, connected)| ClientState {
        id,
        found,
        connected,
    })
    .collect()
}

/// Calls for the AI tab, newest first: one over three hosts and one of each
/// decision a user meets.
fn demo_ai_feed() -> crate::mcp_feed::Feed {
    use crate::mcp_feed::FeedRow;
    const MINUTE: u64 = 60;
    let now = crate::demo_flag::now_secs();
    // Tool, minutes ago, host, command, client, decision, exit code,
    // milliseconds.
    const FLEET: &str = "inspect_hosts";
    const IS_ACTIVE: &str = "systemctl is-active nginx";
    let calls = [
        (
            FLEET,
            1,
            "prod-eu1",
            IS_ACTIVE,
            "Cursor",
            "ran",
            Some(0),
            Some(388),
        ),
        (
            FLEET,
            1,
            "prod-eu2",
            IS_ACTIVE,
            "Cursor",
            "ran",
            Some(3),
            Some(402),
        ),
        (
            FLEET,
            1,
            "aws-api-prod",
            IS_ACTIVE,
            "Cursor",
            "ran",
            Some(0),
            Some(451),
        ),
        (
            "run_command",
            2,
            "prod-eu1",
            "df -h",
            "Cursor",
            "ran",
            Some(0),
            Some(412),
        ),
        (
            "run_command",
            3,
            "prod-eu1",
            "systemctl restart nginx",
            "Cursor",
            "denied",
            None,
            None,
        ),
        (
            "run_command",
            9,
            "monitoring",
            "docker compose pull",
            "Codex CLI",
            "approved",
            Some(1),
            Some(12_400),
        ),
        (
            "run_command",
            14,
            "db-primary",
            "tail -n 50 /var/log/postgresql/postgresql.log",
            "Cursor",
            "ran",
            Some(0),
            Some(287),
        ),
        (
            "run_command",
            21,
            "monitoring",
            "rm -rf /var/lib/grafana/sessions",
            "Codex CLI",
            "declined",
            None,
            None,
        ),
        (
            "run_command",
            38,
            "prod-eu2",
            "uptime",
            "Codex CLI",
            "ran",
            Some(255),
            Some(30_000),
        ),
        (
            "run_command",
            52,
            "aws-api-prod",
            "journalctl -u api --since -1h",
            "Cursor",
            "ran",
            Some(0),
            Some(1_930),
        ),
    ];
    // A call with the time that belongs to its age.
    let call_at = |minutes_ago: u64| {
        let at = now - minutes_ago * MINUTE;
        FeedRow {
            ts: crate::mcp::format_iso8601_utc(at),
            at,
            ..FeedRow::default()
        }
    };
    let mut rows: Vec<FeedRow> = calls
        .into_iter()
        .map(
            |(tool, minutes_ago, host, command, client, decision, exit, ms)| FeedRow {
                tool: tool.to_string(),
                host: Some(host.to_string()),
                command: Some(command.to_string()),
                raw_command: Some(command.to_string()),
                client: Some(client.to_string()),
                decision: decision.to_string(),
                exit,
                ms,
                ..call_at(minutes_ago)
            },
        )
        .collect();
    // The lookup a client starts with: it reads the SSH config alone.
    const LOOKUP_MINUTES_AGO: u64 = 53;
    rows.push(FeedRow {
        tool: "list_hosts".to_string(),
        client: Some("Cursor".to_string()),
        decision: "ran".to_string(),
        ..call_at(LOOKUP_MINUTES_AGO)
    });
    // The approved call carries the limit that asked.
    if let Some(approved) = rows.iter_mut().find(|row| row.decision == "approved") {
        approved.severity = Some("WritesState".to_string());
        approved.limit = Some("ask-always".to_string());
    }
    // The denied call carries what decided, as a real record does.
    if let Some(denied) = rows.iter_mut().find(|row| row.decision == "denied") {
        denied.reason = Some("read-only limit".to_string());
        denied.severity = Some("WritesState".to_string());
        denied.limit = Some("read-only".to_string());
        denied.tag = Some("production".to_string());
    }
    crate::mcp_feed::Feed { rows, cut: false }
}

/// Two calls that wait for an answer, for the approval screen. The plain demo
/// has none, so a screen that needs them asks for them.
pub fn seed_ai_requests(app: &mut App) {
    // How long the calls wait, read against the demo clock.
    const WAITED_SECS: u64 = 120;
    let requests = [
        ("aws-api-staging", "sudo systemctl restart nginx", "Cursor"),
        ("do-work-staging-ams", "sudo apt upgrade -y", "Codex CLI"),
    ]
    .into_iter()
    .map(|(alias, command, client)| {
        let mut request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": alias, "command": command}),
            std::path::Path::new("/demo/ssh/config"),
            crate::demo_flag::now_secs() - WAITED_SECS,
        );
        request.verdict = "runs as root (sudo)".into();
        request.limit = "ask-always".into();
        request.tag = Some("staging".into());
        request.client = Some(client.into());
        request
    })
    .collect();
    app.ai.set_requests(requests);
}

/// Open the file explorer on one host with fixed entries in both panes, so it
/// reads neither the local disk nor a server.
pub fn seed_file_browser(app: &mut App) {
    use crate::file_browser::{BrowserPane, BrowserSort, FileBrowserSession, FileEntry};

    let now = crate::demo_flag::now_secs();
    let entry = |name: &str, size: Option<u64>, hours_ago: u64| FileEntry {
        name: name.to_string(),
        is_dir: size.is_none(),
        size,
        modified: Some((now - hours_ago * HOUR_SECS) as i64),
    };
    let alias = "bastion-ams".to_string();
    // The first row of a pane is "..", so row 2 is the second entry.
    let mut local_list_state = ratatui::widgets::ListState::default();
    local_list_state.select(Some(2));
    let mut remote_list_state = ratatui::widgets::ListState::default();
    remote_list_state.select(Some(0));

    app.file_browser_session = Some(FileBrowserSession {
        alias: alias.clone(),
        askpass: None,
        active_pane: BrowserPane::Local,
        local_path: PathBuf::from("/home/eric/infra"),
        local_entries: vec![
            entry("ansible", None, 26),
            entry("scripts", None, 50),
            entry("docker-compose.yml", Some(2_480), 3),
            entry("nginx.conf", Some(5_312), 5),
            entry("release-2.8.1.tar.gz", Some(48_734_208), 8),
            entry("README.md", Some(1_204), 72),
        ],
        local_list_state,
        local_selected: std::collections::HashSet::from(["nginx.conf".to_string()]),
        local_error: None,
        remote_path: "/srv/app".to_string(),
        remote_entries: vec![
            entry("config", None, 30),
            entry("logs", None, 1),
            entry("releases", None, 8),
            entry(".env.example", Some(612), 200),
            entry("docker-compose.yml", Some(2_391), 120),
            entry("nginx.conf", Some(5_107), 120),
            entry("healthcheck.sh", Some(894), 300),
        ],
        remote_list_state,
        remote_selected: std::collections::HashSet::new(),
        remote_error: None,
        remote_loading: false,
        show_hidden: false,
        sort: BrowserSort::Name,
        confirm_copy: None,
        transferring: None,
        transfer_error: None,
        connection_recorded: true,
    });
    app.set_screen(crate::app::Screen::FileBrowser { alias });
}

/// Record `runs` for `name`. Each run is (timestamp, hosts, hosts that
/// succeeded).
fn record_runs(
    log: &mut crate::snippet_runs::SnippetRunLog,
    name: &str,
    runs: &[(u64, usize, usize)],
) {
    use crate::snippet_runs::RunRecord;
    for &(ts, hosts, ok) in runs {
        log.record(
            name,
            RunRecord {
                ts,
                hosts,
                ok,
                failed: hosts - ok,
            },
        );
    }
}

/// Seed the per-snippet run ledger so the Snippets detail TRACK RECORD verdict
/// and trend chart render with realistic data in `--demo`. Timestamps count
/// back from the demo clock. `deployed` is the time of the newest `deploy` run.
fn seed_demo_snippet_runs(log: &mut crate::snippet_runs::SnippetRunLog, deployed: u64) {
    const DAY: u64 = DAY_SECS;
    let now = crate::demo_flag::now_secs();
    // deploy: a busy, mostly-reliable snippet (one partial failure).
    record_runs(
        log,
        "deploy",
        &[
            (now - 9 * DAY, 3, 3),
            (now - 7 * DAY, 3, 3),
            (now - 6 * DAY, 4, 4),
            (now - 5 * DAY, 4, 3),
            (now - 3 * DAY, 4, 4),
            (now - 2 * DAY, 5, 5),
            (now - DAY, 3, 3),
            (deployed, 3, 3),
        ],
    );
    // backup-db: occasional, with one full failure.
    record_runs(
        log,
        "backup-db",
        &[
            (now - 4 * DAY, 1, 1),
            (now - 2 * DAY, 1, 0),
            (now - DAY, 1, 1),
        ],
    );
    record_runs(
        log,
        "uptime",
        &[
            (now - 6 * DAY, 12, 12),
            (now - 3 * DAY, 12, 12),
            (now - DAY, 14, 14),
        ],
    );
    record_runs(
        log,
        "disk-usage",
        &[
            (now - 8 * DAY, 20, 20),
            (now - 4 * DAY, 20, 19),
            (now - DAY, 22, 22),
        ],
    );
    record_runs(
        log,
        "docker-ps",
        &[(now - 5 * DAY, 8, 8), (now - 2 * DAY, 8, 8)],
    );
    record_runs(
        log,
        "tail-logs",
        &[(now - 7 * DAY, 2, 2), (now - DAY, 3, 3)],
    );
    record_runs(
        log,
        "restart-nginx",
        &[(now - 9 * DAY, 4, 4), (now - 3 * DAY, 4, 3)],
    );
    record_runs(
        log,
        "log-rotate",
        &[(now - 10 * DAY, 6, 6), (now - 2 * DAY, 6, 6)],
    );
    record_runs(
        log,
        "container-prune",
        &[(now - 12 * DAY, 5, 5), (now - 4 * DAY, 5, 4)],
    );
    record_runs(
        log,
        "certbot-renew",
        &[(now - 14 * DAY, 3, 3), (now - 7 * DAY, 3, 3)],
    );
    record_runs(log, "pm2-status", &[(now - 2 * DAY, 1, 1)]);
}

pub fn build_demo_app() -> App {
    build_demo_app_on(None)
}

/// The demo app with its paths taken from `env`. With `Env::empty()` it has no
/// path at all, so it touches nothing on disk.
pub fn build_demo_app_with_env(env: std::sync::Arc<crate::runtime::env::Env>) -> App {
    build_demo_app_on(Some(env))
}

fn build_demo_app_on(env: Option<std::sync::Arc<crate::runtime::env::Env>>) -> App {
    crate::demo_flag::enable();

    let stale_since = crate::demo_flag::now_secs() - DEMO_STALE_AGE_SECS;
    let config = SshConfigFile::from_content(
        &DEMO_SSH_CONFIG.replace("{stale}", &stale_since.to_string()),
        PathBuf::from("/demo/ssh/config"),
    );
    let mut app = match env {
        Some(env) => App::with_env(config, env),
        None => App::new(config),
    };
    app.demo_mode = true;

    // History (timestamps relative to now for sparkline visibility)
    let tunnels = demo_tunnel_snapshots();
    app.history = build_demo_history(&tunnels);
    *app.tunnels.demo_live_snapshots_mut() = tunnels;

    // Provider config — replace disk-loaded config with demo-only providers
    *app.providers.config_mut() = ProviderConfig::parse(DEMO_PROVIDERS);

    // Sync history (timestamps relative to now)
    *app.providers.sync_history_mut() = SyncRecord::load_from_content(&build_demo_sync_history());

    // Snippets
    *app.snippets.store_mut() = SnippetStore::parse(DEMO_SNIPPETS);
    app.snippets.store_mut().set_targets(
        "deploy",
        vec!["prod-eu1".into(), "prod-eu2".into(), "aws-api-prod".into()],
    );
    // A run counts as a connection to each target, so none of them can have a
    // last connection from before it.
    let targets = app.snippets.store().targets_for("deploy").iter();
    let oldest = targets.map(|host| app.history.last_connected(host)).min();
    let deployed = oldest.unwrap_or_else(crate::demo_flag::now_secs) - HOUR_SECS;
    seed_demo_snippet_runs(app.snippets.runs_mut(), deployed);

    // Container cache (timestamps relative to now)
    app.container_state
        .set_cache(containers::parse_container_cache_content(
            &build_demo_container_cache(),
        ));
    seed_demo_inspect_cache(&mut app);
    // One pre-folded host group so a fresh `--demo` boot already
    // showcases the divider's `(N hidden)` summary without the user
    // hunting for the Space binding. Picked `aws-batch-us` because it
    // is not the first group and every container in it runs, so the
    // folded summary reads cleanly.
    app.containers_overview
        .toggle_host_collapsed("aws-batch-us");

    // Ping status (deterministic)
    let reachable = |ms| PingStatus::Reachable { rtt_ms: ms };
    // Ungrouped hosts
    app.ping.insert_status("bastion-ams".into(), reachable(7));
    app.ping.insert_status("gateway-vpn".into(), reachable(11));
    app.ping.insert_status("podman-edge".into(), reachable(28));
    // ProxyJump hosts (normally skipped by pinger, forced reachable for demo)
    app.ping.insert_status("db-primary".into(), reachable(5));
    app.ping.insert_status("monitoring".into(), reachable(8));
    // AWS
    app.ping.insert_status("aws-api-prod".into(), reachable(89));
    app.ping
        .insert_status("aws-api-staging".into(), reachable(92));
    app.ping
        .insert_status("aws-worker-eu".into(), reachable(23));
    app.ping.insert_status("aws-batch-us".into(), reachable(18));
    app.ping.insert_status("aws-ml-eu".into(), reachable(25));
    app.ping
        .insert_status("aws-cache-eu".into(), PingStatus::Unreachable);
    // EU production (work yubikey)
    app.ping.insert_status("prod-eu1".into(), reachable(34));
    app.ping.insert_status("prod-eu2".into(), reachable(36));
    // Customer environment
    app.ping
        .insert_status("customer-jump".into(), reachable(48));
    app.ping
        .insert_status("customer-db-1".into(), reachable(51));
    // Legacy
    app.ping
        .insert_status("legacy-prod".into(), PingStatus::Unreachable);
    // DigitalOcean (work + personal)
    app.ping
        .insert_status("do-work-web-ams".into(), reachable(12));
    app.ping
        .insert_status("do-work-staging-ams".into(), reachable(14));
    app.ping
        .insert_status("do-work-worker-ams".into(), reachable(15));
    app.ping
        .insert_status("do-work-ci-runner".into(), reachable(42));
    app.ping
        .insert_status("do-personal-blog".into(), reachable(19));
    app.ping
        .insert_status("do-personal-mail".into(), reachable(21));
    // Proxmox
    app.ping.insert_status("pve-web-01".into(), reachable(3));
    app.ping.insert_status("pve-web-02".into(), reachable(3));
    app.ping.insert_status("pve-db-01".into(), reachable(2));
    app.ping.insert_status("pve-db-02".into(), reachable(2));
    app.ping.insert_status("pve-redis".into(), reachable(2));
    app.ping.insert_status("pve-mail".into(), reachable(3));
    app.ping.insert_status("pve-monitor".into(), reachable(3));
    app.ping
        .insert_status("pve-backup".into(), PingStatus::Unreachable);
    // Teleport nodes sit behind a ProxyCommand: no direct probe, shown as proxied.
    app.ping
        .insert_status("tp-db-1".into(), PingStatus::Skipped);
    app.ping
        .insert_status("tp-legacy-1".into(), PingStatus::Skipped);

    app.ping.set_has_pinged(true);
    let now = std::time::Instant::now();
    app.ping.set_checked_at(Some(now));
    for alias in app.ping.status_map().keys().cloned().collect::<Vec<_>>() {
        app.ping.record_check(alias, now);
    }

    // Vault SSH cert status (deterministic demo data)
    {
        use crate::vault_ssh::CertStatus;
        let now = std::time::Instant::now();
        // aws-api-prod: valid cert, 6h remaining out of 8h total
        app.vault.insert_cert(
            "aws-api-prod".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 21600,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // aws-worker-eu: valid cert, 45m remaining out of 8h (warning tier)
        app.vault.insert_cert(
            "aws-worker-eu".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 2700,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // aws-batch-us: valid cert, 4h remaining out of 8h
        app.vault.insert_cert(
            "aws-batch-us".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 14400,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // gateway-vpn: valid cert, 7h remaining out of 8h
        app.vault.insert_cert(
            "gateway-vpn".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 25200,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // pve-web-01: valid cert, 3h remaining out of 8h
        app.vault.insert_cert(
            "pve-web-01".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 10800,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // prod-eu1: valid cert, 5h remaining out of 8h
        app.vault.insert_cert(
            "prod-eu1".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 18000,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // prod-eu2: valid cert, 90 seconds remaining out of 8h (red tier — about to expire)
        app.vault.insert_cert(
            "prod-eu2".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 90,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // aws-api-staging: valid cert, 6h 30m remaining out of 8h
        app.vault.insert_cert(
            "aws-api-staging".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 23400,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // pve-db-01: valid cert, 2h 30m remaining out of 8h
        app.vault.insert_cert(
            "pve-db-01".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 9000,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // pve-monitor: valid cert, 4h 30m remaining out of 8h
        app.vault.insert_cert(
            "pve-monitor".into(),
            (
                now,
                CertStatus::Valid {
                    expires_at: 0,
                    remaining_secs: 16200,
                    total_secs: 28800,
                },
                None,
            ),
        );
        // Others left as Missing (Not signed) for variety
    }

    app.keys.set_list(demo_keys());
    if !app.keys.list().is_empty() && app.keys.list_state().selected().is_none() {
        app.keys.list_state_mut().select(Some(0));
    }
    let activity = demo_key_activity(app.keys.list(), &app.history);
    app.keys.set_activity(activity);

    // AI tab: four tags that cover every limit.
    let policy = app.ai.policy_mut();
    for (tag, limit) in [
        ("production", Limit::ReadOnly),
        ("staging", Limit::AskAlways),
        ("internal", Limit::AskAlways),
        ("personal", Limit::NeverAsk),
    ] {
        policy.tags.insert(tag.to_string(), limit);
    }
    app.ai.set_feed(demo_ai_feed());
    app.ai.set_clients(demo_ai_clients());

    // Preferences. Demo boots into Detailed view on both the Host List and
    // the Containers tab so screenshots and the demo recording land on a
    // fully-populated detail panel without an extra `v` keystroke.
    app.hosts_state.set_view_mode(ViewMode::Detailed);
    app.containers_overview
        .set_view_mode_ephemeral(ViewMode::Detailed);
    app.hosts_state.set_sort_mode(SortMode::MostRecent);
    app.hosts_state.set_group_by(GroupBy::None);
    app.ping.set_auto_ping(true);

    // Rebuild display list with sort/group applied
    app.apply_sort();
    app.select_first_host();

    app
}

/// Deterministic demo keys covering the five visual states the Keys tab
/// needs to render: encrypted ed25519, hardware-bound FIDO2, encrypted
/// ed25519 not in agent, plaintext weak RSA, and an orphan deprecated key.
/// The Drunken Bishop blocks are stable strings so visual goldens lock
/// the layout without depending on a real `ssh-keygen` install. The file
/// dates count back from the demo clock.
fn demo_keys() -> Vec<SshKeyInfo> {
    let days_ago = |days: u64| Some(crate::demo_flag::now_secs() - days * DAY_SECS);
    vec![
        SshKeyInfo {
            name: "id_ed25519".into(),
            display_path: "~/.ssh/id_ed25519".into(),
            key_type: "ED25519".into(),
            bits: "256".into(),
            fingerprint: "SHA256:dGVzdGRlbW9rZXlmb3JwdXJwbGVzc2gNcAdGhI".into(),
            comment: "eric@MacBook".into(),
            linked_hosts: vec![
                "bastion-ams".into(),
                "aws-api-prod".into(),
                "aws-api-staging".into(),
            ],
            bishop_art: [
                "+--[ED25519 256]--+",
                "|       .o*+      |",
                "|     . o .=      |",
                "|    o = . .o     |",
                "|   o.o.@.. ..    |",
                "|   +oo*.S +      |",
                "|    +o+. + .     |",
                "|    ..o.o E      |",
                "|     .   . .     |",
                "|        . .o     |",
                "+----[SHA256]-----+",
            ]
            .join("\n"),
            strength_score: 95,
            encrypted: true,
            agent_loaded: true,
            is_certificate: false,
            mtime_ts: days_ago(780),
        },
        SshKeyInfo {
            name: "yubikey_work".into(),
            display_path: "~/.ssh/yubikey_work".into(),
            key_type: "sk-ED25519".into(),
            bits: "256".into(),
            fingerprint: "SHA256:eXVia2V5d29ya2RlbW9rZXlmb3JwdXJwbGUA1bN".into(),
            comment: "yubikey@serial-14829301".into(),
            linked_hosts: vec!["prod-eu1".into(), "prod-eu2".into(), "bastion-ams".into()],
            bishop_art: [
                "+-[SK-ED25519 256]+",
                "|       . o       |",
                "|      o O .      |",
                "|     . O = .     |",
                "|    . X B S      |",
                "|   . o O B *     |",
                "|    o + B + E    |",
                "|     . = + .     |",
                "|      o + .      |",
                "|       . .       |",
                "+----[SHA256]-----+",
            ]
            .join("\n"),
            strength_score: 100,
            encrypted: false,
            agent_loaded: true,
            is_certificate: false,
            mtime_ts: days_ago(240),
        },
        SshKeyInfo {
            name: "customer-x".into(),
            display_path: "~/.ssh/customer-x".into(),
            key_type: "ED25519".into(),
            bits: "256".into(),
            fingerprint: "SHA256:Y3VzdG9tZXJ4ZGVtb2tleWZvcnB1cnBsZXNzaHhUdFg".into(),
            comment: "eric@customer-x".into(),
            linked_hosts: vec!["customer-jump".into(), "customer-db-1".into()],
            bishop_art: [
                "+--[ED25519 256]--+",
                "|         .   .   |",
                "|        + + . o  |",
                "|       o S + . . |",
                "|        + B o.. =|",
                "|         X = +.+ |",
                "|        + B B *E |",
                "|         o + * X.|",
                "|              o +|",
                "|               o |",
                "+----[SHA256]-----+",
            ]
            .join("\n"),
            strength_score: 95,
            encrypted: true,
            agent_loaded: false,
            is_certificate: false,
            mtime_ts: days_ago(540),
        },
        SshKeyInfo {
            name: "id_rsa_legacy".into(),
            display_path: "~/.ssh/id_rsa_legacy".into(),
            key_type: "RSA".into(),
            bits: "2048".into(),
            fingerprint: "SHA256:bGVnYWN5cnNha2V5Zm9ycHVycGxlc3NocFB6TA".into(),
            comment: "deploy@legacy".into(),
            linked_hosts: vec!["legacy-prod".into()],
            bishop_art: [
                "+---[RSA 2048]----+",
                "|     .o++.       |",
                "|    .+o.o.       |",
                "|   . o..*        |",
                "|    o O.B        |",
                "|   . = S +       |",
                "|    o + o ..     |",
                "|     . . + o.    |",
                "|        ..=+E    |",
                "|        .oo+o+.  |",
                "+----[SHA256]-----+",
            ]
            .join("\n"),
            strength_score: 45,
            encrypted: false,
            agent_loaded: true,
            is_certificate: false,
            mtime_ts: days_ago(1_825),
        },
        SshKeyInfo {
            name: "id_rsa.bak".into(),
            display_path: "~/.ssh/id_rsa.bak".into(),
            key_type: "RSA".into(),
            bits: "1024".into(),
            fingerprint: "SHA256:b2xkcnNha2V5Zm9ycHVycGxlc3NoYmFja3VwelpxTA".into(),
            comment: "legacy@old".into(),
            linked_hosts: vec![],
            bishop_art: [
                "+---[RSA 1024]----+",
                "|         .       |",
                "|        ..       |",
                "|       .  .      |",
                "|      .  . o     |",
                "|      ..S +      |",
                "|       =.+ +     |",
                "|      o O + .    |",
                "|       + B oE    |",
                "|        +.+.     |",
                "+----[SHA256]-----+",
            ]
            .join("\n"),
            strength_score: 5,
            encrypted: false,
            agent_loaded: false,
            is_certificate: false,
            mtime_ts: days_ago(2_920),
        },
    ]
}

/// Deterministic activity log for `--demo`. Seeds varied patterns:
///   - id_ed25519: heavy daily use
///   - yubikey_work: bursts on prod-eu1 and prod-eu2 every 2-3 days, beside
///     the daily use of bastion-ams
///   - customer-x: once per week, last 2 days ago
///   - id_rsa_legacy: cold, one touch 14 days ago
///   - id_rsa.bak: no activity (no linked hosts)
///
/// The newest use of every linked host is its last connection in the history,
/// so the key and its hosts show the same moment.
fn demo_key_activity(
    keys: &[SshKeyInfo],
    history: &ConnectionHistory,
) -> crate::key_activity::KeyActivityLog {
    use crate::key_activity::{ConnectEvent, KeyActivityLog};
    const DAY: u64 = DAY_SECS;
    let now = crate::demo_flag::now_secs();

    let mut events: Vec<ConnectEvent> = Vec::new();
    let push = |events: &mut Vec<ConnectEvent>, alias: &str, ts: u64| {
        events.push(ConnectEvent {
            alias: alias.into(),
            ts,
        });
    };

    // The latest use of a day comes this long after its first one.
    const DAY_SPAN_SECS: u64 = 2 * HOUR_SECS;

    // id_ed25519: heavy daily use with a peak around day 7.
    for d in 0u64..30 {
        // Today starts early enough to end before the clock.
        let first = match d {
            0 => now - DAY_SPAN_SECS,
            _ => now - d * DAY,
        };
        let count = match d {
            0 => 3,
            1..=2 => 2,
            6..=8 => 4,
            14..=15 => 3,
            21..=22 => 2,
            _ => 1,
        };
        for i in 0..count {
            push(&mut events, "bastion-ams", first + i * 1800);
        }
        if d % 3 == 0 {
            push(&mut events, "aws-api-prod", first + 3600);
        }
        if d % 5 == 0 {
            push(&mut events, "aws-api-staging", first + DAY_SPAN_SECS);
        }
    }

    // yubikey_work: bursty pattern, every 2-3 days.
    for &d in &[1u64, 3, 5, 8, 10, 12, 15, 18, 21, 25, 28] {
        push(&mut events, "prod-eu1", now - d * DAY);
        push(&mut events, "prod-eu2", now - d * DAY + 600);
    }

    // customer-x: weekly cadence.
    for &d in &[2u64, 9, 16, 23] {
        push(&mut events, "customer-jump", now - d * DAY);
    }

    // id_rsa_legacy: one cold touch two weeks ago.
    push(&mut events, "legacy-prod", now - 14 * DAY);

    // The last connection of a host is its newest use, so nothing follows it.
    events.retain(|e| e.ts < history.last_connected(&e.alias));
    let linked: std::collections::BTreeSet<&String> =
        keys.iter().flat_map(|key| &key.linked_hosts).collect();
    for alias in linked {
        push(&mut events, alias, history.last_connected(alias));
    }

    KeyActivityLog { events }
}

/// Peak rate of a single-client tunnel, as a multiple of its current rate. It
/// leaves room above the current value, as a tunnel past its first burst has.
const TUNNEL_PEAK_FACTOR: u64 = 3;

/// A demo tunnel with one client on one open channel.
struct SingleClientTunnel {
    alias: &'static str,
    kind: crate::tunnel_live::ChannelKind,
    uptime_secs: u64,
    peak_concurrent: u32,
    total_opens: u32,
    idle_secs: u64,
    src: &'static str,
    process: &'static str,
    app: Option<&'static str>,
    pid: u32,
    client_age_secs: u64,
    rx_bps: u64,
    tx_bps: u64,
    /// Recent rx and tx of the client together, oldest first.
    viz_history: [u64; crate::tunnel_live::PEER_VIZ_BUCKETS],
}

/// The demo tunnels with one client. The last history cell is the current
/// rate.
const SINGLE_CLIENT_TUNNELS: &[SingleClientTunnel] = &[
    // A shell that downloads through the SOCKS proxy.
    SingleClientTunnel {
        alias: "gateway-vpn",
        kind: crate::tunnel_live::ChannelKind::Dynamic,
        uptime_secs: 6 * 3600 + 2 * 60,
        peak_concurrent: 4,
        total_opens: 86,
        idle_secs: 0,
        src: "127.0.0.1:41873",
        process: "curl",
        app: None,
        pid: 14_208,
        client_age_secs: 21,
        rx_bps: 180_000,
        tx_bps: 22_000,
        viz_history: [
            0, 24_000, 88_000, 140_000, 196_000, 240_000, 228_000, 210_000, 236_000, 218_000,
            194_000, 202_000,
        ],
    },
    // A browser that uses the model API in the `api` container.
    SingleClientTunnel {
        alias: "aws-ml-eu",
        kind: crate::tunnel_live::ChannelKind::Direct,
        uptime_secs: 3 * 3600 + 41 * 60,
        peak_concurrent: 5,
        total_opens: 42,
        idle_secs: 0,
        src: "127.0.0.1:46651",
        process: "Chrome",
        app: Some("Google Chrome"),
        pid: 2_811,
        client_age_secs: 48 * 60 + 17,
        rx_bps: 520_000,
        tx_bps: 48_000,
        viz_history: [
            320_000, 360_000, 410_000, 440_000, 480_000, 460_000, 510_000, 540_000, 530_000,
            560_000, 580_000, 568_000,
        ],
    },
    // A browser that opens the website in the `nginx` container.
    SingleClientTunnel {
        alias: "do-work-web-ams",
        kind: crate::tunnel_live::ChannelKind::Direct,
        uptime_secs: 26 * 60 + 30,
        peak_concurrent: 4,
        total_opens: 21,
        idle_secs: 2,
        src: "127.0.0.1:58863",
        process: "Firefox",
        app: Some("Firefox"),
        pid: 3_459,
        client_age_secs: 5 * 60 + 2,
        rx_bps: 36_000,
        tx_bps: 8_000,
        viz_history: [
            12_000, 28_000, 12_000, 8_000, 104_000, 76_000, 20_000, 12_000, 8_000, 16_000, 68_000,
            44_000,
        ],
    },
    // A session that checks the second database.
    SingleClientTunnel {
        alias: "pve-db-02",
        kind: crate::tunnel_live::ChannelKind::Direct,
        uptime_secs: 4 * 60 + 51,
        peak_concurrent: 1,
        total_opens: 2,
        idle_secs: 0,
        src: "127.0.0.1:53748",
        process: "psql",
        app: Some("Ghostty"),
        pid: 15_920,
        client_age_secs: 58,
        rx_bps: 150_000,
        tx_bps: 24_000,
        viz_history: [
            0, 32_000, 120_000, 48_000, 16_000, 96_000, 208_000, 88_000, 24_000, 112_000, 224_000,
            174_000,
        ],
    },
    // A check of the application endpoint from a shell.
    SingleClientTunnel {
        alias: "nb-app-01",
        kind: crate::tunnel_live::ChannelKind::Direct,
        uptime_secs: 17 * 60 + 33,
        peak_concurrent: 3,
        total_opens: 29,
        idle_secs: 1,
        src: "127.0.0.1:59482",
        process: "curl",
        app: None,
        pid: 16_455,
        client_age_secs: 11,
        rx_bps: 90_000,
        tx_bps: 15_000,
        viz_history: [
            0, 0, 0, 0, 0, 0, 0, 36_000, 78_000, 124_000, 116_000, 105_000,
        ],
    },
];

/// The live snapshot of a tunnel with one client. Its only open channel is the
/// last one opened.
fn single_client_snapshot(tunnel: &SingleClientTunnel) -> TunnelLiveSnapshot {
    use crate::tunnel_live::{ChannelEventKind, DisplayClient, DisplayEvent, HISTORY_BUCKETS};
    let channel_id = tunnel.total_opens;
    TunnelLiveSnapshot {
        uptime_secs: tunnel.uptime_secs,
        active_channels: 1,
        peak_concurrent: tunnel.peak_concurrent,
        total_opens: tunnel.total_opens,
        idle_secs: tunnel.idle_secs,
        rx_history: [0u64; HISTORY_BUCKETS],
        tx_history: [0u64; HISTORY_BUCKETS],
        current_rx_bps: tunnel.rx_bps,
        current_tx_bps: tunnel.tx_bps,
        peak_rx_bps: tunnel.rx_bps * TUNNEL_PEAK_FACTOR,
        peak_tx_bps: tunnel.tx_bps * TUNNEL_PEAK_FACTOR,
        throughput_ready: true,
        clients: vec![DisplayClient {
            src: tunnel.src.into(),
            process: tunnel.process.into(),
            age_secs: tunnel.client_age_secs,
            pid: tunnel.pid,
            responsible_app: tunnel.app.map(Into::into),
            current_rx_bps: tunnel.rx_bps,
            current_tx_bps: tunnel.tx_bps,
            viz_history: tunnel.viz_history,
            throughput_ready: true,
        }],
        events: vec![DisplayEvent {
            age_secs: tunnel.client_age_secs,
            channel_id,
            kind: ChannelEventKind::Open,
            channel_kind: tunnel.kind,
            duration_secs: None,
            count: 1,
        }],
        currently_open: vec![(channel_id, tunnel.client_age_secs, tunnel.kind)],
        conflict: None,
        last_exit: None,
    }
}

/// The live tunnels of the demo by host, the same on every run. A host with a
/// snapshot reads as running on every screen, without an ssh process.
///
/// Every host with a forward gets a snapshot. The hosts with several clients
/// are written out here: `bastion-ams`, `db-primary`, `pve-redis`,
/// `monitoring`, `do-work-staging-ams`, `pve-db-01` and `pve-monitor`. The
/// hosts with one client come from `SINGLE_CLIENT_TUNNELS`: `gateway-vpn`,
/// `aws-ml-eu`, `do-work-web-ams`, `pve-db-02` and `nb-app-01`.
#[allow(clippy::too_many_lines)] // one long hand-written deterministic data literal
fn demo_tunnel_snapshots() -> HashMap<String, TunnelLiveSnapshot> {
    use crate::tunnel_live::{
        ChannelEventKind, ChannelKind, DisplayClient, DisplayEvent, HISTORY_BUCKETS,
        PEER_VIZ_BUCKETS,
    };

    // Receive-heavy profile: a Postgres replication-like read pattern
    // with bursty tx (queries) and sustained rx (rows). Numbers are
    // bytes-per-second; the renderer scales them for the sparkline.
    let mut rx_history = [0u64; HISTORY_BUCKETS];
    let mut tx_history = [0u64; HISTORY_BUCKETS];
    // Spread the bursts across recent history (right side of the
    // 150-bucket window) so the rendered mountain shows the activity
    // approaching "now" — three peaks at increasing intensity, with
    // quiet gaps between them so decay trails are visible.
    for (i, slot) in rx_history.iter_mut().enumerate() {
        *slot = match i {
            70..=79 => 96_000,
            80..=84 => 256_000,
            85..=89 => 64_000,
            105..=114 => 384_000,
            115..=119 => 192_000,
            135..=139 => 512_000,
            140..=144 => 768_000,
            145..=149 => 384_000,
            _ => 0,
        };
    }
    for (i, slot) in tx_history.iter_mut().enumerate() {
        *slot = match i {
            70..=79 => 6_000,
            80..=84 => 16_000,
            85..=89 => 4_000,
            105..=114 => 24_000,
            115..=119 => 12_000,
            135..=139 => 32_000,
            140..=144 => 48_000,
            145..=149 => 24_000,
            _ => 0,
        };
    }
    let snapshot = TunnelLiveSnapshot {
        uptime_secs: 12 * 60 + 47,
        active_channels: 2,
        peak_concurrent: 7,
        total_opens: 23,
        idle_secs: 4,
        rx_history,
        tx_history,
        current_rx_bps: 768_000,
        current_tx_bps: 48_000,
        peak_rx_bps: 768_000,
        peak_tx_bps: 48_000,
        throughput_ready: true,
        clients: {
            // Synthesize realistic 12-cell histories per client. Cells
            // are ~2s each, so the window covers the last ~24 seconds.
            let psql_history = [
                12_000u64, 16_000, 32_000, 96_000, 128_000, 256_000, 384_000, 512_000, 384_000,
                256_000, 384_000, 512_000,
            ];
            let ssh_history = [
                4_000u64, 8_000, 8_000, 12_000, 8_000, 12_000, 16_000, 12_000, 8_000, 12_000,
                16_000, 24_000,
            ];
            let safari_history = [
                0u64, 0, 4_000, 8_000, 16_000, 24_000, 16_000, 8_000, 4_000, 8_000, 12_000, 32_000,
            ];
            let curl_history = [0u64, 0, 0, 0, 0, 0, 0, 0, 0, 8_000, 96_000, 220_000];
            vec![
                DisplayClient {
                    src: "127.0.0.1:54321".into(),
                    process: "psql".into(),
                    age_secs: 4,
                    pid: 8123,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 480_000,
                    current_tx_bps: 32_000,
                    viz_history: psql_history,
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:54398".into(),
                    process: "ssh".into(),
                    age_secs: 12,
                    pid: 8200,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 20_000,
                    current_tx_bps: 4_000,
                    viz_history: ssh_history,
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:54390".into(),
                    process: "WebKit.Networking".into(),
                    age_secs: 38,
                    pid: 8456,
                    responsible_app: Some("Safari".into()),
                    current_rx_bps: 28_000,
                    current_tx_bps: 4_000,
                    viz_history: safari_history,
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:54392".into(),
                    process: "WebKit.Networking".into(),
                    age_secs: 62,
                    pid: 8457,
                    responsible_app: Some("Safari".into()),
                    current_rx_bps: 0,
                    current_tx_bps: 0,
                    viz_history: [0u64; PEER_VIZ_BUCKETS],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:51209".into(),
                    process: "curl".into(),
                    age_secs: 3,
                    pid: 9412,
                    responsible_app: None,
                    current_rx_bps: 220_000,
                    current_tx_bps: 0,
                    viz_history: curl_history,
                    throughput_ready: true,
                },
            ]
        },
        events: vec![
            DisplayEvent {
                age_secs: 4,
                channel_id: 25,
                kind: ChannelEventKind::Open,
                channel_kind: ChannelKind::Dynamic,
                duration_secs: None,
                count: 1,
            },
            DisplayEvent {
                age_secs: 18,
                channel_id: 24,
                kind: ChannelEventKind::Close,
                channel_kind: ChannelKind::Dynamic,
                duration_secs: Some(8),
                count: 1,
            },
            DisplayEvent {
                age_secs: 38,
                channel_id: 23,
                kind: ChannelEventKind::Open,
                channel_kind: ChannelKind::Dynamic,
                duration_secs: None,
                count: 1,
            },
            DisplayEvent {
                age_secs: 47,
                channel_id: 22,
                kind: ChannelEventKind::Close,
                channel_kind: ChannelKind::Dynamic,
                duration_secs: Some(13),
                count: 1,
            },
            DisplayEvent {
                age_secs: 55,
                channel_id: 21,
                kind: ChannelEventKind::Close,
                channel_kind: ChannelKind::Direct,
                duration_secs: Some(40),
                count: 1,
            },
        ],
        // Three channels still open at snapshot time. Combined with the
        // closed events above, the swimlane shows 5 lanes total in the
        // 60-second window: ch#21, ch#22, ch#23, ch#24, ch#25 plus one
        // long-running direct channel (ch#20) that started before the
        // window.
        currently_open: vec![
            (20, 95, ChannelKind::Direct),
            (23, 38, ChannelKind::Dynamic),
            (25, 4, ChannelKind::Dynamic),
        ],
        conflict: None,
        last_exit: None,
    };
    let mut snapshots = HashMap::from([("bastion-ams".to_string(), snapshot)]);

    // db-primary: sustained OLTP workload through a Postgres tunnel.
    // Four concurrent client processes, four open channels, ~47 minutes
    // of uptime — the canonical "this tunnel has been carrying real
    // production traffic for a while" snapshot. Profile contrasts with
    // bastion-ams (which is a fresher, burstier replication-style host).
    snapshots.insert(
        "db-primary".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 47 * 60 + 12,
            active_channels: 4,
            peak_concurrent: 5,
            total_opens: 38,
            idle_secs: 1,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 320_000,
            current_tx_bps: 24_000,
            peak_rx_bps: 540_000,
            peak_tx_bps: 64_000,
            throughput_ready: true,
            clients: vec![
                DisplayClient {
                    src: "127.0.0.1:48201".into(),
                    process: "psql".into(),
                    age_secs: 12,
                    pid: 4421,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 168_000,
                    current_tx_bps: 12_000,
                    viz_history: [
                        96_000u64, 128_000, 144_000, 160_000, 152_000, 176_000, 168_000, 184_000,
                        160_000, 144_000, 168_000, 168_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:48312".into(),
                    process: "psql".into(),
                    age_secs: 89,
                    pid: 4488,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 88_000,
                    current_tx_bps: 8_000,
                    viz_history: [
                        72_000u64, 80_000, 96_000, 104_000, 88_000, 96_000, 88_000, 96_000,
                        104_000, 88_000, 80_000, 88_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:48450".into(),
                    process: "pg_dump".into(),
                    age_secs: 142,
                    pid: 4612,
                    responsible_app: None,
                    current_rx_bps: 56_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        24_000u64, 32_000, 48_000, 64_000, 72_000, 88_000, 96_000, 80_000, 64_000,
                        56_000, 48_000, 56_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:48601".into(),
                    process: "prometheus".into(),
                    age_secs: 305,
                    pid: 4701,
                    responsible_app: None,
                    current_rx_bps: 8_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        4_000u64, 8_000, 8_000, 8_000, 4_000, 8_000, 8_000, 8_000, 8_000, 8_000,
                        8_000, 8_000,
                    ],
                    throughput_ready: true,
                },
            ],
            events: vec![
                DisplayEvent {
                    age_secs: 12,
                    channel_id: 18,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
                DisplayEvent {
                    age_secs: 32,
                    channel_id: 17,
                    kind: ChannelEventKind::Close,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: Some(45),
                    count: 1,
                },
            ],
            currently_open: vec![
                (15, 305, ChannelKind::Direct),
                (16, 142, ChannelKind::Direct),
                (18, 12, ChannelKind::Direct),
                (19, 89, ChannelKind::Direct),
            ],
            conflict: None,
            last_exit: None,
        },
    );

    // pve-redis: bursty cache access from a few short-lived clients.
    // Just-started tunnel (8m), one of the clients still in the
    // "sampling…" warmup window so the renderer exercises the
    // not-yet-throughput-ready branch alongside live ones.
    snapshots.insert(
        "pve-redis".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 8 * 60 + 33,
            active_channels: 3,
            peak_concurrent: 4,
            total_opens: 14,
            idle_secs: 0,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 88_000,
            current_tx_bps: 56_000,
            peak_rx_bps: 256_000,
            peak_tx_bps: 192_000,
            throughput_ready: true,
            clients: vec![
                DisplayClient {
                    src: "127.0.0.1:55102".into(),
                    process: "redis-cli".into(),
                    age_secs: 6,
                    pid: 7821,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 72_000,
                    current_tx_bps: 48_000,
                    viz_history: [
                        4_000u64, 8_000, 32_000, 96_000, 4_000, 8_000, 64_000, 128_000, 16_000,
                        4_000, 96_000, 120_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:55245".into(),
                    process: "node".into(),
                    age_secs: 24,
                    pid: 7905,
                    responsible_app: None,
                    current_rx_bps: 16_000,
                    current_tx_bps: 8_000,
                    viz_history: [
                        8_000u64, 12_000, 16_000, 24_000, 16_000, 12_000, 16_000, 24_000, 16_000,
                        12_000, 20_000, 24_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:55401".into(),
                    process: "python3".into(),
                    age_secs: 2,
                    pid: 8002,
                    responsible_app: None,
                    current_rx_bps: 0,
                    current_tx_bps: 0,
                    viz_history: [0u64; PEER_VIZ_BUCKETS],
                    throughput_ready: false,
                },
            ],
            events: vec![
                DisplayEvent {
                    age_secs: 2,
                    channel_id: 12,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
                DisplayEvent {
                    age_secs: 6,
                    channel_id: 11,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
                DisplayEvent {
                    age_secs: 18,
                    channel_id: 9,
                    kind: ChannelEventKind::Close,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: Some(34),
                    count: 1,
                },
            ],
            currently_open: vec![
                (10, 24, ChannelKind::Direct),
                (11, 6, ChannelKind::Direct),
                (12, 2, ChannelKind::Direct),
            ],
            conflict: None,
            last_exit: None,
        },
    );

    // monitoring: a long-running, mostly-idle tunnel. Single grafana
    // dashboard tab keeping a steady ~5 KB/s of websocket chatter. The
    // detail panel exercises the "active but quiet" rendering — bps
    // values muted, single open channel, hours of uptime.
    snapshots.insert(
        "monitoring".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 2 * 3600 + 14 * 60 + 8,
            active_channels: 1,
            peak_concurrent: 2,
            total_opens: 11,
            idle_secs: 38,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 4_800,
            current_tx_bps: 1_200,
            peak_rx_bps: 96_000,
            peak_tx_bps: 24_000,
            throughput_ready: true,
            clients: vec![DisplayClient {
                src: "127.0.0.1:39112".into(),
                process: "Chrome".into(),
                age_secs: 8 * 60 + 12,
                pid: 612,
                responsible_app: Some("Google Chrome".into()),
                current_rx_bps: 4_800,
                current_tx_bps: 1_200,
                viz_history: [
                    3_200u64, 4_800, 4_800, 5_600, 4_800, 4_800, 6_400, 4_800, 4_800, 5_600, 4_800,
                    4_800,
                ],
                throughput_ready: true,
            }],
            events: vec![DisplayEvent {
                age_secs: 8 * 60 + 12,
                channel_id: 7,
                kind: ChannelEventKind::Open,
                channel_kind: ChannelKind::Direct,
                duration_secs: None,
                count: 1,
            }],
            currently_open: vec![(7, (8 * 60 + 12) as u64, ChannelKind::Direct)],
            conflict: None,
            last_exit: None,
        },
    );

    // do-work-staging-ams: just-opened staging Postgres tunnel. CI just pushed
    // a migration, so the panel exercises the "fresh tunnel + active
    // psql session" combination. Lower throughput than db-primary, fewer
    // clients, no decay trail yet (uptime < 1 channel rotation).
    snapshots.insert(
        "do-work-staging-ams".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 5 * 60 + 22,
            active_channels: 2,
            peak_concurrent: 2,
            total_opens: 4,
            idle_secs: 1,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 96_000,
            current_tx_bps: 12_000,
            peak_rx_bps: 256_000,
            peak_tx_bps: 32_000,
            throughput_ready: true,
            clients: vec![
                DisplayClient {
                    src: "127.0.0.1:62013".into(),
                    process: "psql".into(),
                    age_secs: 18,
                    pid: 11_204,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 80_000,
                    current_tx_bps: 10_000,
                    viz_history: [
                        16_000u64, 32_000, 64_000, 128_000, 96_000, 64_000, 96_000, 128_000,
                        80_000, 64_000, 96_000, 80_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:62041".into(),
                    process: "node".into(),
                    age_secs: 92,
                    pid: 11_310,
                    responsible_app: None,
                    current_rx_bps: 16_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        8_000u64, 12_000, 16_000, 16_000, 12_000, 16_000, 20_000, 16_000, 16_000,
                        12_000, 16_000, 16_000,
                    ],
                    throughput_ready: true,
                },
            ],
            events: vec![
                DisplayEvent {
                    age_secs: 18,
                    channel_id: 4,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
                DisplayEvent {
                    age_secs: 92,
                    channel_id: 3,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
            ],
            currently_open: vec![(3, 92, ChannelKind::Direct), (4, 18, ChannelKind::Direct)],
            conflict: None,
            last_exit: None,
        },
    );

    // pve-db-01: self-hosted Postgres on Proxmox. Mid-traffic profile —
    // an Elixir/BEAM application server holds a persistent pool while a
    // human is poking around in DataGrip. Showcases mixed long-lived
    // (BEAM) and short-lived (DataGrip) channel patterns.
    snapshots.insert(
        "pve-db-01".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 22 * 60 + 4,
            active_channels: 3,
            peak_concurrent: 4,
            total_opens: 19,
            idle_secs: 0,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 248_000,
            current_tx_bps: 18_000,
            peak_rx_bps: 412_000,
            peak_tx_bps: 36_000,
            throughput_ready: true,
            clients: vec![
                DisplayClient {
                    src: "127.0.0.1:51012".into(),
                    process: "beam.smp".into(),
                    age_secs: 21 * 60 + 48,
                    pid: 5_013,
                    responsible_app: None,
                    current_rx_bps: 168_000,
                    current_tx_bps: 12_000,
                    viz_history: [
                        140_000u64, 152_000, 168_000, 144_000, 160_000, 172_000, 168_000, 156_000,
                        168_000, 160_000, 168_000, 168_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:51208".into(),
                    process: "datagrip".into(),
                    age_secs: 14,
                    pid: 5_904,
                    responsible_app: Some("DataGrip".into()),
                    current_rx_bps: 64_000,
                    current_tx_bps: 4_000,
                    viz_history: [
                        4_000u64, 8_000, 16_000, 96_000, 128_000, 64_000, 32_000, 48_000, 96_000,
                        64_000, 48_000, 64_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:51310".into(),
                    process: "psql".into(),
                    age_secs: 47,
                    pid: 6_001,
                    responsible_app: Some("Ghostty".into()),
                    current_rx_bps: 16_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        8_000u64, 12_000, 16_000, 16_000, 12_000, 16_000, 16_000, 12_000, 16_000,
                        16_000, 12_000, 16_000,
                    ],
                    throughput_ready: true,
                },
            ],
            events: vec![
                DisplayEvent {
                    age_secs: 14,
                    channel_id: 31,
                    kind: ChannelEventKind::Open,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: None,
                    count: 1,
                },
                DisplayEvent {
                    age_secs: 28,
                    channel_id: 30,
                    kind: ChannelEventKind::Close,
                    channel_kind: ChannelKind::Direct,
                    duration_secs: Some(74),
                    count: 1,
                },
            ],
            currently_open: vec![
                (29, 21 * 60 + 48, ChannelKind::Direct),
                (31, 14, ChannelKind::Direct),
                (32, 47, ChannelKind::Direct),
            ],
            conflict: None,
            last_exit: None,
        },
    );

    // pve-monitor: Grafana + Prometheus combo. Two browser dashboards
    // pulling websocket updates plus a remote Prometheus scraper hitting
    // the federation endpoint every 15s. Demonstrates a forward used by
    // multiple humans simultaneously, with periodic spikes when panels
    // refresh. Both directives (3000, 9090) share this one snapshot.
    snapshots.insert(
        "pve-monitor".to_string(),
        TunnelLiveSnapshot {
            uptime_secs: 18 * 60 + 41,
            active_channels: 3,
            peak_concurrent: 3,
            total_opens: 24,
            idle_secs: 2,
            rx_history: [0u64; HISTORY_BUCKETS],
            tx_history: [0u64; HISTORY_BUCKETS],
            current_rx_bps: 56_000,
            current_tx_bps: 8_000,
            peak_rx_bps: 192_000,
            peak_tx_bps: 24_000,
            throughput_ready: true,
            clients: vec![
                DisplayClient {
                    src: "127.0.0.1:43210".into(),
                    process: "Chrome".into(),
                    age_secs: 12 * 60 + 4,
                    pid: 3_311,
                    responsible_app: Some("Google Chrome".into()),
                    current_rx_bps: 32_000,
                    current_tx_bps: 4_000,
                    viz_history: [
                        12_000u64, 16_000, 96_000, 32_000, 16_000, 24_000, 128_000, 32_000, 16_000,
                        24_000, 96_000, 32_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:43298".into(),
                    process: "Chrome".into(),
                    age_secs: 4 * 60 + 18,
                    pid: 3_312,
                    responsible_app: Some("Google Chrome".into()),
                    current_rx_bps: 16_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        8_000u64, 12_000, 64_000, 16_000, 12_000, 16_000, 96_000, 16_000, 12_000,
                        16_000, 64_000, 16_000,
                    ],
                    throughput_ready: true,
                },
                DisplayClient {
                    src: "127.0.0.1:43501".into(),
                    process: "prometheus".into(),
                    age_secs: 18 * 60 + 11,
                    pid: 3_888,
                    responsible_app: None,
                    current_rx_bps: 8_000,
                    current_tx_bps: 2_000,
                    viz_history: [
                        4_000u64, 4_000, 24_000, 4_000, 4_000, 4_000, 24_000, 4_000, 4_000, 4_000,
                        24_000, 4_000,
                    ],
                    throughput_ready: true,
                },
            ],
            events: vec![DisplayEvent {
                age_secs: 4 * 60 + 18,
                channel_id: 22,
                kind: ChannelEventKind::Open,
                channel_kind: ChannelKind::Direct,
                duration_secs: None,
                count: 1,
            }],
            currently_open: vec![
                (20, 18 * 60 + 11, ChannelKind::Direct),
                (21, 12 * 60 + 4, ChannelKind::Direct),
                (22, 4 * 60 + 18, ChannelKind::Direct),
            ],
            conflict: None,
            last_exit: None,
        },
    );

    for tunnel in SINGLE_CLIENT_TUNNELS {
        snapshots.insert(tunnel.alias.to_string(), single_client_snapshot(tunnel));
    }
    snapshots
}

/// Seed the upgrade toast so `--demo` always demonstrates the what's new flow.
/// Kept out of `build_demo_app` so visual regression tests get a stable baseline.
pub fn seed_whats_new_toast(app: &mut App) {
    let version = env!("CARGO_PKG_VERSION");
    app.status_center
        .set_toast_message(Some(crate::app::StatusMessage {
            text: crate::messages::whats_new_toast::upgraded(version),
            class: crate::app::MessageClass::Success,
            tick_count: 0,
            sticky: true,
            created_at: std::time::Instant::now(),
        }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::MutexGuard;

    /// RAII guard that holds the shared test lock (`build_demo_app` flips the
    /// global `DEMO_MODE` flag) and resets that flag on drop, panics included.
    /// The MutexGuard is held (not read) to keep the lock alive for the
    /// duration of the test.
    struct DemoGuard(#[allow(dead_code)] MutexGuard<'static, ()>);

    impl Drop for DemoGuard {
        fn drop(&mut self) {
            crate::demo_flag::disable();
        }
    }

    /// Build demo app under the shared test lock plus an RAII guard that
    /// resets the global flag.
    fn demo_app() -> (App, DemoGuard) {
        let lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let app = build_demo_app();
        (app, DemoGuard(lock))
    }

    #[test]
    fn seeded_ai_requests_open_the_approval_screen() {
        let (mut app, _guard) = demo_app();
        assert!(
            app.ai.requests().is_empty(),
            "the plain demo has no calls waiting"
        );
        seed_ai_requests(&mut app);
        app.ai_open_approval();
        assert!(matches!(app.screen, crate::app::Screen::AiApproval));
        for request in app.ai.requests() {
            let alias = request.args["alias"].as_str().expect("alias");
            assert!(
                app.hosts_state.list().iter().any(|h| h.alias == alias),
                "{alias} is a demo host"
            );
        }
    }

    #[test]
    fn seeded_file_browser_fills_both_panes() {
        let (mut app, _guard) = demo_app();
        seed_file_browser(&mut app);
        assert!(matches!(app.screen, crate::app::Screen::FileBrowser { .. }));
        let session = app.file_browser_session.as_ref().expect("session");
        assert!(!session.remote_loading);
        for entries in [&session.local_entries, &session.remote_entries] {
            assert!(entries.iter().any(|e| e.is_dir), "a folder");
            assert!(entries.iter().any(|e| !e.is_dir), "a file");
            assert!(
                entries.iter().all(|e| e.is_dir || e.size.is_some()),
                "every file has a size"
            );
        }
    }

    /// Hosts in the demo config, without the `pve-*` pattern. The landing page
    /// bundle grows with it.
    const DEMO_HOST_COUNT: usize = 35;
    /// Hosts that carry at least one forward.
    const HOSTS_WITH_FORWARDS: usize = 12;
    /// Hosts with a container listing.
    const HOSTS_WITH_CONTAINERS: usize = 15;
    /// Hosts with a signed Vault SSH certificate.
    const HOSTS_WITH_CERT: usize = 10;
    /// Snippets in the demo store, each with a run history.
    const DEMO_SNIPPET_COUNT: usize = 11;

    #[test]
    fn demo_app_has_expected_hosts() {
        let (app, _guard) = demo_app();
        assert_eq!(app.hosts_state.list().len(), DEMO_HOST_COUNT);
    }

    #[test]
    fn demo_data_covers_the_agreed_share_of_hosts() {
        let (app, _guard) = demo_app();
        let hosts = app.hosts_state.list().to_vec();
        assert_eq!(hosts.len(), DEMO_HOST_COUNT);

        let with_forwards: Vec<&str> = hosts
            .iter()
            .filter(|h| h.tunnel_count > 0)
            .map(|h| h.alias.as_str())
            .collect();
        assert_eq!(with_forwards.len(), HOSTS_WITH_FORWARDS);
        let live = app.tunnels.demo_live_snapshots();
        assert_eq!(live.len(), HOSTS_WITH_FORWARDS);
        for alias in with_forwards {
            assert!(
                live.contains_key(alias),
                "{alias} has forwards and no live data"
            );
        }

        assert_eq!(app.container_state.cache_len(), HOSTS_WITH_CONTAINERS);
        for alias in app.container_state.cache().keys() {
            assert!(
                hosts.iter().any(|h| &h.alias == alias),
                "{alias} is no demo host"
            );
        }

        assert_eq!(app.vault.cert_cache().len(), HOSTS_WITH_CERT);
        for alias in app.vault.cert_cache().keys() {
            let host = hosts
                .iter()
                .find(|h| &h.alias == alias)
                .expect("a demo host");
            let role = crate::vault_ssh::resolve_vault_role(
                host.vault_ssh.as_deref(),
                host.provider.as_deref(),
                host.provider_label.as_deref(),
                app.providers.config(),
            );
            assert!(role.is_some(), "{alias} has a certificate and no role");
        }

        assert_eq!(app.history.entries().len(), DEMO_HOST_COUNT);
        for host in &hosts {
            assert!(
                app.history.entry(&host.alias).is_some(),
                "{} has no history",
                host.alias
            );
        }

        let snippets = &app.snippets.store().snippets;
        assert_eq!(snippets.len(), DEMO_SNIPPET_COUNT);
        for snippet in snippets {
            assert!(
                app.snippets.runs().run_count(&snippet.name) > 0,
                "{} has no runs",
                snippet.name
            );
        }
    }

    #[test]
    fn demo_containers_show_every_state() {
        let (app, _guard) = demo_app();
        for (alias, name, state, health) in [
            ("prod-eu2", "api", "restarting", None),
            ("aws-ml-eu", "worker", "paused", None),
            ("pve-db-02", "postgres", "running", Some("unhealthy")),
            ("do-personal-blog", "certbot", "exited", None),
        ] {
            let container = demo_container(&app, alias, name);
            assert_eq!(container.state, state, "{alias}/{name}");
            let inspect = app.containers_overview.inspect_cache().entries[&container.id]
                .result
                .as_ref()
                .expect("inspect data");
            assert_eq!(inspect.health.as_deref(), health, "{alias}/{name}");
        }
        let unhealthy = app
            .containers_overview
            .inspect_cache()
            .entries
            .values()
            .filter_map(|e| e.result.as_ref().ok())
            .filter(|i| i.health.as_deref() == Some("unhealthy"))
            .count();
        assert_eq!(unhealthy, 1, "one unhealthy container");
    }

    fn demo_container<'a>(
        app: &'a App,
        alias: &str,
        name: &str,
    ) -> &'a crate::containers::ContainerInfo {
        app.container_state
            .cache_entry(alias)
            .and_then(|entry| entry.containers.iter().find(|c| c.names == name))
            .unwrap_or_else(|| panic!("no {name} on {alias}"))
    }

    #[test]
    fn demo_container_logs_end_on_what_their_state_says() {
        let (app, _guard) = demo_app();
        for (alias, name, tail) in [
            ("prod-eu2", "api", "process exited code=1"),
            ("bastion-ams", "certbot", "Renewal check complete, exiting"),
            (
                "do-personal-blog",
                "certbot",
                "Renewal check complete, exiting",
            ),
            ("do-work-web-ams", "sidekiq", "rss=254MB limit=256MB"),
            ("podman-edge", "loki", "heartbeat ok"),
        ] {
            let id = &demo_container(&app, alias, name).id;
            let logs = app.containers_overview.logs_cache().entries[id]
                .result
                .as_ref()
                .expect("logs");
            let last = logs.last().expect("a last line");
            assert!(last.ends_with(tail), "{alias}/{name}: {last}");
            assert!(
                !logs.iter().any(|l| l.contains("shutdown")),
                "{alias}/{name} shows a shutdown"
            );
        }
    }

    /// The `v` key switches the Containers page between two views.
    const CONTAINER_VIEWS: usize = 2;

    /// The bundle has a state for each scroll position, each selected row in
    /// view and each view of the page.
    #[test]
    fn demo_container_list_fits_the_landing_page_bundle() {
        let (mut app, _guard) = demo_app();
        app.top_page = crate::app::TopPage::Containers;
        let rows = crate::ui::containers_overview::visible_items(&app).len();
        app.ui
            .containers_overview_state_mut()
            .select(Some(rows - 1));
        crate::ui::render_to_buffer(
            &mut app,
            crate::demo_bundle::DEMO_COLS,
            crate::demo_bundle::DEMO_ROWS,
        );
        // With the last row selected, the offset is the furthest scroll.
        let offset = app.ui.containers_overview_state().offset();
        assert!(offset > 0, "the list scrolls");
        let states = (offset + 1) * (rows - offset) * CONTAINER_VIEWS;
        assert!(
            states <= crate::demo_bundle::MAX_STATES_PER_PAGE,
            "{rows} rows give {states} states"
        );
    }

    /// The tunnel list takes the rows it needs and the live panel gets the
    /// rest, so a long list would hide part of the panel.
    #[test]
    fn demo_tunnel_panel_shows_every_client_and_channel() {
        let (mut app, _guard) = demo_app();
        app.top_page = crate::app::TopPage::Tunnels;
        app.ui.tunnels_overview_state_mut().select(Some(0));
        let buf = crate::ui::render_to_buffer(
            &mut app,
            crate::demo_bundle::DEMO_COLS,
            crate::demo_bundle::DEMO_ROWS,
        );
        let text: String = (0..buf.area.height)
            .map(|y| {
                let row: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
                row + "\n"
            })
            .collect();
        for client in ["curl", "→ psql", "→ ssh", "→ 2 conn"] {
            assert!(text.contains(client), "no client {client}:\n{text}");
        }
        for channel in ["ch#25", "ch#23", "ch#20", "ch#24"] {
            assert!(text.contains(channel), "no channel {channel}:\n{text}");
        }
    }

    #[test]
    fn demo_container_ids_are_unique() {
        let (app, _guard) = demo_app();
        let mut seen = std::collections::HashSet::new();
        for (alias, entry) in app.container_state.cache() {
            for c in &entry.containers {
                assert!(seen.insert(&c.id), "{alias}/{} reuses an id", c.names);
            }
        }
    }

    #[test]
    fn demo_inspect_data_agrees_with_the_listing() {
        let (app, _guard) = demo_app();
        for entry in app.container_state.cache().values() {
            for c in &entry.containers {
                let inspect = app.containers_overview.inspect_cache().entries[&c.id]
                    .result
                    .as_ref()
                    .expect("inspect data");
                let live = matches!(c.state.as_str(), "running" | "paused");
                assert_eq!(inspect.pid.is_some(), live, "{} pid", c.names);
                if let Some(code) = crate::ui::design::parse_container_exit_code(&c.status) {
                    assert_eq!(inspect.exit_code, code, "{} exit code", c.names);
                }
            }
        }
    }

    /// An age in the words of a listing Status.
    fn age_in_words(secs: u64) -> String {
        match secs {
            s if s >= DAY_SECS => format!("{} days", s / DAY_SECS),
            s if s >= HOUR_SECS => format!("{} hours", s / HOUR_SECS),
            s => format!("{s} seconds"),
        }
    }

    #[test]
    fn demo_container_dates_agree_with_the_listing() {
        let (app, _guard) = demo_app();
        let clock = crate::demo_flag::now_secs();
        let mut wrong = Vec::new();
        for (alias, entry) in app.container_state.cache() {
            for c in &entry.containers {
                let inspect = app.containers_overview.inspect_cache().entries[&c.id]
                    .result
                    .as_ref()
                    .expect("inspect data");
                let at = |ts: &str| crate::mcp_feed::parse_ts(ts).expect("a UTC time");
                let (created, started) = (at(&inspect.created_at), at(&inspect.started_at));
                let live = matches!(c.state.as_str(), "running" | "paused");
                assert_eq!(inspect.finished_at.is_empty(), live, "{alias}/{}", c.names);
                let since = if live {
                    started
                } else {
                    at(&inspect.finished_at)
                };
                if created >= started || started > since || since > clock {
                    wrong.push(format!("{alias}/{}: dates out of order", c.names));
                    continue;
                }
                let age = clock - since;
                let agrees = if c.status.is_empty() {
                    DEMO_PODMAN_AGES.contains(&(c.names.as_str(), age))
                } else if live {
                    c.status.trim_end_matches(" (Paused)") == format!("Up {}", age_in_words(age))
                } else {
                    c.status.ends_with(&format!(") {} ago", age_in_words(age)))
                };
                if !agrees {
                    wrong.push(format!(
                        "{alias}/{}: listing '{}', inspect {}",
                        c.names,
                        c.status,
                        age_in_words(age)
                    ));
                }
            }
        }
        wrong.sort();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The demo app with the demo clock at `clock`. Call it under a guard.
    fn demo_app_at(clock: u64) -> App {
        crate::demo_flag::set_clock(clock);
        let mut app = build_demo_app();
        seed_ai_requests(&mut app);
        seed_file_browser(&mut app);
        app.set_screen(crate::app::Screen::HostList);
        app
    }

    /// Lines of the full log screen, as `l` asks for them.
    const FULL_LOG_LINES: usize = 200;

    /// Seconds between two lines of the full log screen.
    const FULL_LOG_STEP_SECS: u64 = 3;

    /// Every instant in the demo data, by name.
    fn demo_instants(app: &App) -> std::collections::BTreeMap<String, u64> {
        let utc = |ts: &str| crate::mcp_feed::parse_ts(ts).expect("a UTC time");
        let mut all = std::collections::BTreeMap::new();
        for (alias, entry) in app.container_state.cache() {
            all.insert(format!("{alias} listing"), entry.timestamp);
            for c in &entry.containers {
                let name = format!("{alias}/{}", c.names);
                let inspected = &app.containers_overview.inspect_cache().entries[&c.id];
                all.insert(format!("{name} inspected"), inspected.timestamp);
                let inspect = inspected.result.as_ref().expect("inspect data");
                all.insert(format!("{name} created"), utc(&inspect.created_at));
                all.insert(format!("{name} started"), utc(&inspect.started_at));
                if !inspect.finished_at.is_empty() {
                    all.insert(format!("{name} finished"), utc(&inspect.finished_at));
                }
                let logged = &app.containers_overview.logs_cache().entries[&c.id];
                all.insert(format!("{name} logged"), logged.timestamp);
                for (i, line) in logged.result.as_ref().expect("logs").iter().enumerate() {
                    if let Some(secs) = log_line_secs(line) {
                        all.insert(format!("{name} log {i}"), secs);
                    }
                    if let Some((_, day)) = line.split_once(" expires on ") {
                        all.insert(format!("{name} expiry"), utc(&format!("{day}T00:00:00Z")));
                    }
                }
                let full = crate::containers::demo_log_lines(&c.names, FULL_LOG_LINES);
                for (i, line) in full.iter().enumerate() {
                    let secs = log_line_secs(line).expect("a time");
                    all.insert(format!("{name} full log {i}"), secs);
                }
            }
        }
        for (i, row) in app.ai.feed().rows.iter().enumerate() {
            all.insert(format!("ai call {i} time"), utc(&row.ts));
            all.insert(format!("ai call {i} age"), row.at);
        }
        for (i, request) in app.ai.requests().iter().enumerate() {
            all.insert(format!("ai request {i}"), request.created);
        }
        for key in app.keys.list() {
            all.insert(
                format!("key {}", key.name),
                key.mtime_ts.expect("a key date"),
            );
        }
        for (i, event) in app.keys.activity().events.iter().enumerate() {
            all.insert(format!("key use {i}"), event.ts);
        }
        for (name, runs) in &app.snippets.runs().runs {
            for (i, run) in runs.iter().enumerate() {
                all.insert(format!("snippet {name} run {i}"), run.ts);
            }
        }
        for (alias, entry) in app.history.entries() {
            all.insert(format!("{alias} connected"), entry.last_connected);
            for (i, ts) in entry.timestamps.iter().enumerate() {
                all.insert(format!("{alias} connection {i}"), *ts);
            }
        }
        for (provider, record) in app.providers.sync_history() {
            all.insert(format!("{provider} sync"), record.timestamp);
        }
        for host in app.hosts_state.list() {
            if let Some(stale) = host.stale {
                all.insert(format!("{} stale", host.alias), stale);
            }
        }
        let session = app.file_browser_session.as_ref().expect("file browser");
        for entry in session.local_entries.iter().chain(&session.remote_entries) {
            let modified = entry.modified.expect("a file date");
            all.insert(
                format!("file {} {:?}", entry.name, entry.size),
                modified.try_into().expect("after 1970"),
            );
        }
        all
    }

    /// Moves the clock to the same month and day of the next year. A date past
    /// February can still shift by one day: the certbot expiry crosses
    /// 29 February 2028.
    const LATER_SECS: u64 = 365 * DAY_SECS;

    #[test]
    fn every_demo_date_moves_with_the_demo_clock() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        let pinned = demo_instants(&demo_app_at(pin));
        // The first step puts the clock in January, with dates on both sides
        // of the new year.
        for step in [PAST_NEW_YEAR_SECS, LATER_SECS] {
            let later = demo_instants(&demo_app_at(pin + step));
            assert!(pinned.keys().eq(later.keys()), "the same dates exist");
            let stuck: Vec<String> = pinned
                .iter()
                .filter(|(name, secs)| later[*name] != **secs + step)
                .map(|(name, secs)| format!("{name}: {secs} and {}", later[name]))
                .collect();
            assert!(
                stuck.is_empty(),
                "{} of {} dates do not follow the clock:\n{}",
                stuck.len(),
                pinned.len(),
                stuck.join("\n")
            );
        }
    }

    /// Takes the clock from the end of December into the next year.
    const PAST_NEW_YEAR_SECS: u64 = 10 * DAY_SECS;

    #[test]
    fn no_demo_date_lies_after_the_demo_clock() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + PAST_NEW_YEAR_SECS] {
            let late: Vec<String> = demo_instants(&demo_app_at(clock))
                .into_iter()
                // A certificate ends after today by design.
                .filter(|(name, secs)| !name.ends_with(" expiry") && *secs > clock)
                .map(|(name, secs)| format!("{name}: {} s after the clock", secs - clock))
                .collect();
            assert!(late.is_empty(), "at {clock}:\n{}", late.join("\n"));
        }
    }

    #[test]
    fn a_rarely_used_key_reads_like_its_pattern() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + LATER_SECS] {
            let app = demo_app_at(clock);
            for (name, days, label) in
                [("id_rsa_legacy", 14, "2w ago"), ("customer-x", 2, "2d ago")]
            {
                let key = app.keys.list().iter().find(|k| k.name == name);
                let hosts = &key.expect("a demo key").linked_hosts;
                let newest = app.keys.activity().last_use_for_aliases(hosts);
                let newest = newest.expect("a use");
                assert_eq!(clock - newest, days * DAY_SECS, "{name}");
                let shown = crate::key_activity::humanize_last_use(clock, newest);
                assert_eq!(shown, label, "{name}");
            }
        }
    }

    #[test]
    fn a_stale_host_was_last_connected_before_it_went_stale() {
        let (app, _guard) = demo_app();
        for host in app.hosts_state.list() {
            if let Some(stale) = host.stale {
                let last = app.history.last_connected(&host.alias);
                assert!(last < stale, "{}", host.alias);
            }
        }
    }

    #[test]
    fn connections_of_a_host_never_follow_its_last_one() {
        let (app, _guard) = demo_app();
        for &(alias, ..) in DEMO_HISTORY_SPEC {
            let entry = app.history.entry(alias).expect("a history");
            let newest = entry.timestamps.iter().max();
            assert_eq!(newest, Some(&entry.last_connected), "{alias}");
        }
    }

    #[test]
    fn a_snippet_run_is_not_newer_than_the_last_connection_of_its_targets() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + PAST_NEW_YEAR_SECS, pin + LATER_SECS] {
            let app = demo_app_at(clock);
            let mut checked = 0;
            for snippet in &app.snippets.store().snippets {
                let targets = app.snippets.store().targets_for(&snippet.name).iter();
                let oldest = targets.map(|host| app.history.last_connected(host)).min();
                let newest = app.snippets.runs().last_run(&snippet.name);
                if let (Some(oldest), Some(run)) = (oldest, newest) {
                    checked += 1;
                    assert!(
                        run.ts <= oldest,
                        "{}: ran {} s ago, a target was last connected {} s ago",
                        snippet.name,
                        clock - run.ts,
                        clock - oldest
                    );
                }
            }
            assert!(checked > 0, "a demo snippet has targets and runs");
        }
    }

    #[test]
    fn hosts_without_a_tunnel_or_a_stated_age_keep_one_hour_per_rung() {
        let (app, _guard) = demo_app();
        let clock = crate::demo_flag::now_secs();
        let rungs = DEMO_HISTORY_SPEC
            .iter()
            .filter(|(_, _, _, last)| last.is_none());
        let mut checked = 0;
        for (rung, (alias, ..)) in (0u64..).zip(rungs) {
            if !app.tunnels.active_contains(alias) {
                checked += 1;
                let age = clock - app.history.last_connected(alias);
                assert_eq!(age, rung * HOUR_SECS, "{alias}");
            }
        }
        assert!(checked > 0, "a demo host has no tunnel");
    }

    #[test]
    fn a_host_was_last_connected_no_earlier_than_its_tunnel_started() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + PAST_NEW_YEAR_SECS, pin + LATER_SECS] {
            let app = demo_app_at(clock);
            let live = app.tunnels.demo_live_snapshots();
            assert_eq!(live.len(), HOSTS_WITH_FORWARDS);
            let mut wrong: Vec<String> = live
                .iter()
                .map(|(alias, tunnel)| {
                    let age = clock - app.history.last_connected(alias);
                    (alias, age, tunnel.uptime_secs)
                })
                .filter(|(_, age, uptime)| age > uptime)
                .map(|(alias, age, uptime)| {
                    format!("{alias}: connected {age} s ago, tunnel up {uptime} s")
                })
                .collect();
            wrong.sort_unstable();
            assert!(wrong.is_empty(), "at {clock}:\n{}", wrong.join("\n"));
        }
    }

    #[test]
    fn a_demo_tunnel_reads_as_running_on_every_screen() {
        /// Tall enough for every section of the detail panel.
        const TALL_ROWS: u16 = 80;
        let cols = crate::demo_bundle::DEMO_COLS;
        let draw = |app: &mut App| -> Vec<String> {
            let buf = crate::ui::render_to_buffer(app, cols, TALL_ROWS);
            buf.content()
                .chunks(usize::from(cols))
                .map(|row| row.iter().map(|cell| cell.symbol()).collect())
                .collect()
        };
        let (mut app, _guard) = demo_app();
        assert!(app.tunnels.active().is_empty(), "no process runs");

        app.top_page = crate::app::TopPage::Tunnels;
        let page = draw(&mut app);
        for host in app.hosts_state.list().to_vec() {
            let name = format!(" {} ", host.alias);
            let running = format!("{}{name}", crate::ui::design::ICON_ONLINE);
            let rows = page.iter().filter(|row| row.contains(&name));
            let marked = rows.clone().filter(|row| row.contains(&running)).count();
            assert_eq!(rows.count(), usize::from(host.tunnel_count), "{name}");
            assert_eq!(marked, usize::from(host.tunnel_count), "{name}");
        }

        app.top_page = crate::app::TopPage::Hosts;
        for host in app.hosts_state.list().to_vec() {
            let alias = host.alias.as_str();
            let running = host.tunnel_count > 0;
            assert_eq!(app.tunnels.active_contains(alias), running, "{alias}");
            if !running {
                continue;
            }
            app.screen = crate::app::Screen::HostList;
            app.select_host_by_alias(alias);
            let detail = draw(&mut app).join("\n");
            assert!(detail.contains("TUNNELS (active)"), "{alias}:\n{detail}");

            app.refresh_tunnel_list(alias);
            app.screen = crate::app::Screen::TunnelList {
                alias: alias.to_string(),
            };
            let overlay = draw(&mut app).join("\n");
            assert!(overlay.contains("[running]"), "{alias}:\n{overlay}");
            assert!(
                overlay.contains(crate::messages::footer::ENTER_STOP.trim()),
                "{alias}:\n{overlay}"
            );
        }
        app.open_jump(crate::app::JumpMode::Hosts);
        let jump = app.jump.as_ref().expect("jump is open");
        let tunnels: Vec<bool> = jump
            .hits()
            .iter()
            .filter_map(|hit| match hit {
                crate::app::JumpHit::Tunnel(tunnel) => Some(tunnel.active),
                _ => None,
            })
            .collect();
        assert!(!tunnels.is_empty(), "Jump lists tunnels");
        assert!(tunnels.iter().all(|active| *active), "{tunnels:?}");
    }

    #[test]
    fn the_newest_use_of_a_key_is_the_last_connection_of_its_hosts() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + LATER_SECS] {
            let app = demo_app_at(clock);
            let mut wrong = Vec::new();
            for key in app.keys.list() {
                let newest = app.keys.activity().last_use_for_aliases(&key.linked_hosts);
                let hosts = key.linked_hosts.iter();
                let connected = hosts.map(|h| app.history.last_connected(h)).max();
                if newest != connected {
                    let age = |at: Option<u64>| at.map(|at| clock as i64 - at as i64);
                    wrong.push(format!(
                        "{}: used {:?} s ago, connected {:?} s ago",
                        key.name,
                        age(newest),
                        age(connected)
                    ));
                }
            }
            assert!(wrong.is_empty(), "at {clock}:\n{}", wrong.join("\n"));
        }
    }

    #[test]
    fn each_ai_call_shows_the_time_that_belongs_to_its_age() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + LATER_SECS] {
            let app = demo_app_at(clock);
            let rows = &app.ai.feed().rows;
            assert!(!rows.is_empty());
            for row in rows {
                let at = crate::mcp_feed::parse_ts(&row.ts).expect("a UTC time");
                assert!(at < clock, "{row:?}");
                assert_eq!(
                    ConnectionHistory::format_time_ago(row.at),
                    format!("{}m", (clock - at) / 60),
                    "{row:?}"
                );
            }
        }
    }

    #[test]
    fn the_full_log_ends_at_the_demo_clock() {
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        for clock in [pin, pin + LATER_SECS] {
            let mut app = demo_app_at(clock);
            let (alias, id, name) = ("aws-api-staging", "f9a0b1c2d3e4", "api");
            app.container_state.set_logs_view(crate::app::LogsView {
                alias: alias.to_string(),
                container_id: id.to_string(),
                container_name: name.to_string(),
                body: Vec::new(),
                fetched_at: 0,
                error: None,
                scroll: 0,
                last_render_height: 0,
                search: None,
            });
            app.set_screen(crate::app::Screen::ContainerLogs);
            crate::handler::event_loop::containers::handle_container_logs_complete(
                &mut app,
                alias.to_string(),
                id.to_string(),
                name.to_string(),
                Ok(crate::containers::demo_log_lines(name, FULL_LOG_LINES)),
            );
            let view = app.container_state.logs_view().expect("the log screen");
            assert_eq!(view.fetched_at, clock, "the age in the title counts from 0");
            for (back, line) in view.body.iter().rev().enumerate() {
                let secs = log_line_secs(line).expect("a time");
                assert_eq!(secs, clock - back as u64 * FULL_LOG_STEP_SECS, "{line}");
            }
        }
    }

    /// A terminal that has room for the detail panel on every page.
    const WIDE_COLS: u16 = 180;
    const WIDE_ROWS: u16 = 60;

    /// Comes before the date in the certbot log.
    const CERT_EXPIRY: &str = " expires on ";

    /// The text on screen with every year of this century masked. The month
    /// and day of the certbot expiry are masked too, because they can shift.
    fn screen_without_years(app: &mut App) -> String {
        let buf = crate::ui::render_to_buffer(app, WIDE_COLS, WIDE_ROWS);
        let mut text: Vec<char> = Vec::new();
        for y in 0..buf.area.height {
            text.extend((0..buf.area.width).flat_map(|x| buf[(x, y)].symbol().chars()));
            text.push('\n');
        }
        for i in 0..text.len().saturating_sub(3) {
            if text[i..i + 2] == ['2', '0'] && text[i + 2..i + 4].iter().all(char::is_ascii_digit) {
                text[i + 2..i + 4].fill('#');
            }
        }
        let mut text: String = text.into_iter().collect();
        if let Some(at) = text.find(CERT_EXPIRY) {
            let month = at + CERT_EXPIRY.len() + "20##".len();
            text.replace_range(month..month + "-03-02".len(), "-##-##");
        }
        text
    }

    #[test]
    fn the_demo_differs_only_in_its_dates_a_year_later() {
        use crate::app::TopPage;
        let (_, _guard) = demo_app();
        let pin = crate::demo_flag::PINNED_NOW_SECS;
        let screens = |clock: u64| {
            let mut app = demo_app_at(clock);
            let mut screens = Vec::new();
            for page in [
                TopPage::Hosts,
                TopPage::Containers,
                TopPage::Snippets,
                TopPage::Keys,
                TopPage::Ai,
            ] {
                app.top_page = page;
                screens.push(screen_without_years(&mut app));
            }
            app.top_page = TopPage::Containers;
            let certbot = crate::ui::containers_overview::visible_items(&app)
                .iter()
                .position(|item| item.as_container().is_some_and(|c| c.name == "certbot"));
            app.ui.containers_overview_state_mut().select(certbot);
            let screen = screen_without_years(&mut app);
            assert!(screen.contains(CERT_EXPIRY), "the certbot log is in view");
            screens.push(screen);
            app.top_page = TopPage::Hosts;
            app.hosts_state.set_sort_mode(SortMode::Frecency);
            app.apply_sort();
            screens.push(screen_without_years(&mut app));
            seed_file_browser(&mut app);
            screens.push(screen_without_years(&mut app));
            screens
        };
        for (now, later) in screens(pin).iter().zip(screens(pin + LATER_SECS)) {
            assert!(*now == later, "{now}\n{later}");
        }
    }

    /// The time a log line carries, in any format of the demo logs. A syslog
    /// line has no year, so it gets the last one that is not after the demo
    /// clock.
    fn log_line_secs(line: &str) -> Option<u64> {
        let clock = crate::demo_flag::now_secs();
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let is_time = |s: &str| {
            s.char_indices().all(|(i, c)| match i {
                2 | 5 => c == ':',
                _ => c.is_ascii_digit(),
            })
        };
        // A digit in front means that the match starts inside a year.
        let at = (0..line.len().saturating_sub(7)).find(|&i| {
            !line[..i].ends_with(|c: char| c.is_ascii_digit())
                && line.get(i..i + 8).is_some_and(is_time)
        })?;
        let time = &line[at..at + 8];
        let words: Vec<&str> = line[..at]
            .trim_end_matches(['T', ' ', ':'])
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let month = |name: &str| MONTHS.iter().position(|m| *m == name).map(|i| i + 1);
        let last = *words.last()?;
        let before = words[words.len().checked_sub(2)?];
        let secs = |year: &str, month: usize, day: &str| {
            crate::mcp_feed::parse_ts(&format!("{year}-{month:02}-{day:0>2}T{time}Z"))
        };
        let (year, month, day) = match month(before) {
            Some(m) if last.len() == 4 => (last, m, words[words.len().checked_sub(3)?]),
            Some(m) => {
                let today = crate::mcp::format_iso8601_utc(clock);
                let year: u64 = today.split('-').next()?.parse().ok()?;
                return secs(&year.to_string(), m, last)
                    .filter(|at| *at <= clock)
                    .or_else(|| secs(&(year - 1).to_string(), m, last));
            }
            None => (
                words[words.len().checked_sub(3)?],
                before.parse().ok()?,
                last,
            ),
        };
        secs(year, month, day)
    }

    #[test]
    fn log_line_times_are_read_in_every_format() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let expected = crate::mcp_feed::parse_ts("2026-12-04T08:01:12Z");
        for line in [
            r#"172.18.0.5 - - [04/Dec/2026:08:01:12 +0000] "GET / HTTP/1.1" 200 2"#,
            "[2026-12-04 08:01:12] INFO ready",
            "1:M 04 Dec 2026 08:01:12.123 * Ready",
            "ts=2026-12-04T08:01:12Z level=info",
            "Dec  4 08:01:12 dnsmasq[1]: started",
        ] {
            assert_eq!(log_line_secs(line), expected, "{line}");
        }
        assert_eq!(log_line_secs("tick: heartbeat ok"), None);
    }

    /// Latest first log line of a container, counted from its start.
    const FIRST_LOG_SPAN_SECS: u64 = 30;

    /// Number of containers whose log lines carry a time.
    const CONTAINERS_WITH_DATED_LOGS: usize = 21;

    /// Names of the containers whose log lines carry no time.
    const NAMES_WITH_UNDATED_LOGS: &[&str] = &[
        "api",
        "app",
        "app-backend",
        "caddy",
        "celery",
        "certbot",
        "flower",
        "loki",
        "podman-api",
        "scheduler",
        "sidekiq",
        "valkey",
        "webapp",
        "wireguard",
        "worker",
        "worker-1",
        "worker-2",
    ];

    #[test]
    fn demo_log_lines_lie_between_the_start_and_the_end() {
        let (app, _guard) = demo_app();
        let mut dated = 0;
        let mut wrong = Vec::new();
        for (alias, entry) in app.container_state.cache() {
            for c in &entry.containers {
                let inspect = app.containers_overview.inspect_cache().entries[&c.id]
                    .result
                    .as_ref()
                    .expect("inspect data");
                let logs = app.containers_overview.logs_cache().entries[&c.id]
                    .result
                    .as_ref()
                    .expect("logs");
                let times: Vec<u64> = logs.iter().filter_map(|l| log_line_secs(l)).collect();
                let (Some(first), Some(last)) = (times.first(), times.last()) else {
                    assert!(
                        NAMES_WITH_UNDATED_LOGS.contains(&c.names.as_str()),
                        "{alias}/{}: no time read in its log and not listed as undated",
                        c.names
                    );
                    continue;
                };
                dated += 1;
                assert_eq!(times.len(), logs.len(), "{alias}/{} dates all", c.names);
                let start = crate::mcp_feed::parse_ts(&inspect.started_at).expect("start");
                let end = crate::mcp_feed::parse_ts(&inspect.finished_at)
                    .unwrap_or(crate::demo_flag::now_secs());
                if !times.is_sorted() {
                    wrong.push(format!("{alias}/{}: lines out of order", c.names));
                }
                if *first < start || *first > start + FIRST_LOG_SPAN_SECS {
                    let line = &logs[0];
                    wrong.push(format!(
                        "{alias}/{}: starts {}, first line {line}",
                        c.names, inspect.started_at
                    ));
                }
                if *last > end {
                    wrong.push(format!("{alias}/{}: a line after the end", c.names));
                }
            }
        }
        wrong.sort();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(dated, CONTAINERS_WITH_DATED_LOGS);
    }

    #[test]
    fn the_last_log_line_of_a_stopped_container_sits_at_its_stop() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let started = crate::demo_flag::now_secs() - 9 * DAY_SECS;
        let finished = started + 2 * DAY_SECS;
        let dates = ContainerDates {
            created: started,
            started,
            finished: Some(finished),
        };
        for name in ["nginx", "postgres", "grafana"] {
            let logs = container_demo_logs(name, &dates);
            let last = log_line_secs(logs.last().expect("a line")).expect("a time");
            assert!(last <= finished, "{name}");
            assert!(finished - last < HOUR_SECS, "{name}");
        }
    }

    #[test]
    fn a_status_without_an_age_gives_none() {
        for status in ["", "Up", "Up many days", "Created", "Exited (0)"] {
            assert_eq!(status_age_secs(status), None, "{status}");
        }
    }

    #[test]
    fn demo_app_has_categorized_pattern() {
        let (app, _guard) = demo_app();
        // The pve-* pattern drives the per-category pattern detail panel in
        // --demo. Its directives must span several categories incl. a long key.
        let pve = app
            .hosts_state
            .patterns()
            .iter()
            .find(|p| p.pattern == "pve-*")
            .expect("demo must include a pve-* pattern");
        let keys: Vec<&str> = pve.directives.iter().map(|(k, _)| k.as_str()).collect();
        assert!(keys.contains(&"SetEnv"), "expected ENVIRONMENT directive");
        assert!(
            keys.contains(&"PubkeyAcceptedAlgorithms"),
            "expected a long AUTHENTICATION keyword"
        );
        assert!(
            keys.contains(&"ControlMaster"),
            "expected MULTIPLEXING directive"
        );
    }

    #[test]
    fn demo_app_has_providers() {
        let (app, _guard) = demo_app();
        // aws + digitalocean:work + digitalocean:personal + proxmox + teleport
        // + netbox = 6
        assert_eq!(app.providers.config().configured_providers().len(), 6);
    }

    #[test]
    fn demo_app_has_history() {
        let (app, _guard) = demo_app();
        assert_eq!(app.history.entries().len(), DEMO_HOST_COUNT);
    }

    #[test]
    fn demo_app_has_snippets() {
        let (app, _guard) = demo_app();
        assert_eq!(app.snippets.store().snippets.len(), DEMO_SNIPPET_COUNT);
    }

    #[test]
    fn demo_app_shows_an_interactive_snippet() {
        let (app, _guard) = demo_app();
        let pm2 = app.snippets.store().get("pm2-status").expect("pm2-status");
        assert!(pm2.interactive);
    }

    #[test]
    fn demo_app_seeds_snippet_run_ledger() {
        let (app, _guard) = demo_app();
        let runs = app.snippets.runs();
        assert_eq!(runs.run_count("deploy"), 8);
        assert_eq!(runs.run_count("backup-db"), 3);
        // deploy is mostly reliable; backup-db has one full failure (2/3).
        assert!(runs.success_rate("deploy").unwrap() > 0.9);
        assert!((runs.success_rate("backup-db").unwrap() - 2.0 / 3.0).abs() < 1e-9);
        // A name without runs has no ledger entry.
        assert_eq!(runs.run_count("no-such-snippet"), 0);
    }

    #[test]
    fn demo_app_has_containers() {
        let (app, _guard) = demo_app();
        assert_eq!(app.container_state.cache_len(), HOSTS_WITH_CONTAINERS);
        assert!(app.container_state.cache_contains("bastion-ams"));
        assert!(app.container_state.cache_contains("db-primary"));
        assert!(app.container_state.cache_contains("do-work-web-ams"));
        assert!(app.container_state.cache_contains("pve-web-01"));
        assert!(app.container_state.cache_contains("aws-api-staging"));
        assert!(app.container_state.cache_contains("aws-batch-us"));
        assert!(app.container_state.cache_contains("gateway-vpn"));
        assert!(app.container_state.cache_contains("podman-edge"));
        assert_eq!(
            app.container_state
                .cache_entry("podman-edge")
                .unwrap()
                .runtime,
            crate::containers::ContainerRuntime::Podman
        );
    }

    #[test]
    fn demo_app_has_ping_status() {
        let (app, _guard) = demo_app();
        assert!(app.ping.has_pinged());
        assert!(app.ping.checked_at().is_some());
        assert_eq!(
            app.ping.status_of("bastion-ams"),
            Some(&PingStatus::Reachable { rtt_ms: 7 })
        );
        assert_eq!(
            app.ping.status_of("aws-cache-eu"),
            Some(&PingStatus::Unreachable)
        );
        assert_eq!(
            app.ping.status_of("pve-backup"),
            Some(&PingStatus::Unreachable)
        );
        assert_eq!(
            app.ping.status_of("monitoring"),
            Some(&PingStatus::Reachable { rtt_ms: 8 })
        );
    }

    #[test]
    fn demo_app_has_keys() {
        let (app, _guard) = demo_app();
        // Five keys covering the five visual states the tab must render:
        // encrypted ed25519, hardware-bound FIDO2, encrypted ed25519 not in
        // agent, plaintext weak RSA, and an orphan deprecated key.
        assert_eq!(app.keys.list().len(), 5);
    }

    #[test]
    fn demo_keys_have_bishop_art_and_strength() {
        let (app, _guard) = demo_app();
        // Every demo key must populate the new SshKeyInfo fields so the
        // visual goldens render bishop blocks and strength meters.
        for key in app.keys.list() {
            assert!(
                key.bishop_art.lines().count() == 11,
                "demo key {} should have 11 bishop lines, got {}",
                key.name,
                key.bishop_art.lines().count(),
            );
            assert!(
                key.strength_score > 0,
                "demo key {} has zero strength",
                key.name
            );
        }
    }

    #[test]
    fn demo_app_has_sync_history() {
        let (app, _guard) = demo_app();
        assert_eq!(app.providers.sync_history().len(), 5);
    }

    #[test]
    fn demo_mode_flag_is_set() {
        let (app, _guard) = demo_app();
        assert!(app.demo_mode);
    }

    #[test]
    fn demo_app_has_vault_ssh_config() {
        let (app, _guard) = demo_app();
        // Two providers have vault_role (inheritance for their hosts).
        let aws = app.providers.config().section("aws").expect("aws section");
        assert!(
            !aws.vault_role.is_empty(),
            "aws provider should have vault_role set"
        );
        let pve = app
            .providers
            .config()
            .section("proxmox")
            .expect("proxmox section");
        assert!(
            !pve.vault_role.is_empty(),
            "proxmox provider should have vault_role set"
        );
        assert!(
            !pve.vault_addr.is_empty(),
            "proxmox provider should have vault_addr set"
        );
        // At least one host has a per-host vault_ssh override.
        let override_host = app
            .hosts_state
            .list()
            .iter()
            .find(|h| h.vault_ssh.as_deref().is_some_and(|s| !s.is_empty()));
        assert!(
            override_host.is_some(),
            "demo should have a host with a vault_ssh override"
        );
    }

    #[test]
    fn demo_app_has_stale_hosts() {
        let (app, _guard) = demo_app();
        let cache = app
            .hosts_state
            .list()
            .iter()
            .find(|h| h.alias == "aws-cache-eu");
        assert!(cache.is_some());
        assert!(cache.unwrap().stale.is_some());
        let backup = app
            .hosts_state
            .list()
            .iter()
            .find(|h| h.alias == "pve-backup");
        assert!(backup.is_some());
        assert!(backup.unwrap().stale.is_some());
    }

    #[test]
    fn demo_sorted_provider_names() {
        let (app, _guard) = demo_app();
        let names = app.sorted_provider_names();
        // First 5 should be our configured providers (with sync history)
        let configured: Vec<&str> = names.iter().take(5).map(|s| s.as_str()).collect();
        assert!(
            configured.contains(&"aws"),
            "aws missing from top 5: {:?}",
            configured
        );
        assert!(
            configured.contains(&"digitalocean"),
            "digitalocean missing from top 5: {:?}",
            configured
        );
        assert!(
            configured.contains(&"proxmox"),
            "proxmox missing from top 5: {:?}",
            configured
        );
        assert!(
            configured.contains(&"teleport"),
            "teleport missing from top 5: {:?}",
            configured
        );
        assert!(
            configured.contains(&"netbox"),
            "netbox missing from top 5: {:?}",
            configured
        );
        // No other provider should have a checkmark (be configured)
        for name in &names[5..] {
            assert!(
                app.providers.config().section(name).is_none(),
                "unexpected configured provider: {}",
                name
            );
        }
    }

    #[test]
    fn demo_app_has_correct_preferences() {
        let (app, _guard) = demo_app();
        assert_eq!(app.hosts_state.view_mode(), ViewMode::Detailed);
        assert_eq!(app.containers_overview.view_mode(), ViewMode::Detailed);
        assert_eq!(app.hosts_state.sort_mode(), SortMode::MostRecent);
        assert_eq!(app.hosts_state.group_by(), &GroupBy::None);
        assert!(app.ping.auto_ping());
        assert!(!app.hosts_state.display_list().is_empty());
    }
}
