use super::*;

fn split(command: &str) -> Result<Vec<Vec<String>>, NotRead> {
    let all = stages(command, &mut Vec::new())?;
    Ok(all.into_iter().map(|stage| stage.words).collect())
}

#[test]
fn common_reads_pass() {
    let reads = [
        "ls -la /var/log",
        "df -h",
        "uptime",
        "free -m",
        "ps aux",
        "top -bn1",
        "tail -n 50 /var/log/syslog",
        "grep -i error /var/log/syslog | tail -n 20",
        "cat /etc/os-release",
        "wc -l < /etc/hosts",
        "ls /nope 2>/dev/null",
        "ls /nope > /dev/null",
        "ls /nope >> /dev/null",
        "cd /srv/app && ls",
        "ls /etc/hosts || echo missing",
        "ps aux | sort -k3 -r | head -n 5",
        "cut -d: -f1 /etc/passwd | sort | uniq -c",
        "sort -t: -k3 -n /etc/passwd",
        "sort -k2,2n -u names",
        "uniq -f1 -c names",
        "file -b /bin/ls",
        "sensors",
        "date",
        "date +%s",
        "date -u --iso-8601=seconds",
        "hostname",
        "hostname -f",
        "ip addr",
        "ip -br addr show",
        "ip route get 1.1.1.1",
        "ifconfig",
        "ifconfig -a",
        "netstat -tlnp",
        "netstat -rn",
        "top -b -n 1",
        "systemctl",
        "systemctl --failed",
        "systemctl is-system-running",
        "ss -tlnp",
        "ss -tlnp sport = :22",
        "ping -c 3 10.0.0.1",
        "ping -c3 -W2 10.0.0.1",
        "lsof -i :443",
        "lsof -nP -iTCP:8080 -sTCP:LISTEN",
        "lspci -v",
        "lspci -nn -s 00:1f.2",
        "uniq -c access.log",
        "sort --reverse names",
        "ls /var/log/*.log",
        "cat /etc/nginx/conf.d/*.conf | grep listen",
        "service nginx.service status",
        "systemctl status nginx",
        "systemctl --no-pager status nginx",
        "systemctl list-units --state=failed",
        "service nginx status",
        "journalctl -u nginx -n 100 --no-pager",
        "journalctl --since=today -p err",
        "journalctl -unginx -n50 -perr",
        "systemctl show nginx -p ActiveState --value",
        "systemctl status nginx -n 20 --no-pager",
        "loginctl list-sessions --no-legend",
        "dmesg -T",
        "dmesg -lerr,warn",
        "crontab -l",
        "docker ps -a",
        "docker logs --tail 50 web",
        "docker inspect web",
        "docker compose ps",
        "docker container ls",
        "podman images",
        "docker-compose ps",
        "docker-compose logs --tail 20 web",
        "apt list --installed",
        "apt-cache policy nginx",
        "dpkg -l",
        "dpkg -L nginx",
        "rpm -qa",
        "yum list installed",
        "pacman -Q",
        "pacman -Qi nginx",
        "iptables -L -n -v",
        "iptables -S",
        "nft list ruleset",
        "sysctl -a",
        "sysctl net.ipv4.ip_forward",
        "mount",
        "fdisk -l",
        "timedatectl",
        "echo 'rm -rf /'",
        "echo \"; rm x\"",
        "ls 'a;b'",
        "journalctl -u api --since -1h",
        "journalctl -S -30min -U -5min",
    ];
    for command in reads {
        assert!(reads_only(command), "should read: {command}");
        // The gate runs a read only when the impact check agrees.
        assert_eq!(
            crate::snippet_impact::analyze_command(command).verdict(),
            crate::snippet_impact::Severity::ReadOnly,
            "the impact check calls it a change: {command}"
        );
    }
}

#[test]
fn chronyc_passes_a_report_alone_or_with_one_known_option() {
    for command in [
        "chronyc tracking",
        "chronyc sources -v",
        "chronyc sources -a",
    ] {
        assert!(reads_only(command), "should read: {command}");
    }
    for command in [
        "chronyc tracking makestep",
        "chronyc sources -v makestep",
        "chronyc -m tracking makestep",
        "chronyc -h other tracking",
        "chronyc makestep",
        "chronyc",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_relative_time_is_a_value_only_behind_a_time_option() {
    assert!(is_relative_time("-1h"));
    assert!(is_relative_time("-30min"));
    assert!(is_relative_time("-5"));
    for word in ["1h", "-h", "-", "--1h", "-1H", "-1h=x", "-1 h"] {
        assert!(!is_relative_time(word), "{word}");
    }
    for command in [
        "journalctl -u api -1h",
        "journalctl --since=today -1h",
        "journalctl --since -1h -1h",
        "journalctl --since -K",
        "journalctl --since -1h --rotate",
        "journalctl -o -1h",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_tool_that_can_run_a_program_is_not_on_the_list() {
    // Even the plainest form of these counts as a change: a script, a
    // config file or an option can make each of them write or run.
    for (command, name) in [
        ("sed -n 1,20p /etc/hosts", "sed"),
        ("awk '{print $1}' access.log", "awk"),
        ("find /var/log -name app.log", "find"),
        ("git status", "git"),
        ("git -C /srv/app diff", "git"),
        ("kubectl get pods", "kubectl"),
        ("tar tzf backup.tgz", "tar"),
        ("xxd /etc/hostname", "xxd"),
        ("rg listen /etc/nginx", "rg"),
        ("tree /srv", "tree"),
        ("zgrep error app.log.gz", "zgrep"),
        ("nslookup example.com", "nslookup"),
    ] {
        let off_list = Err(vec![NotRead::Command(name.to_string())]);
        assert_eq!(check(command), off_list, "{command}");
    }
}

#[test]
fn a_listed_tool_passes_with_its_known_options_alone() {
    for command in [
        "sort -T /tmp names",
        "sort -S 1K names",
        "sort --files0-from=list",
        "sort --rev names",
        "uniq --group names",
        "file -m magic /bin/ls",
        "file -z archive.gz",
        "sensors -c /tmp/conf",
        "ss -F /tmp/filter",
        "ss -N other -tln",
        "ss -E",
        "lsof -k /tmp/kernel",
        "lsof -r 1",
        "lspci -q",
        "lspci -H1",
        "ping -s 65000 10.0.0.1",
        "ping -i 0.2 10.0.0.1",
        "ping -b 10.0.0.255",
        "journalctl -D /tmp/journal",
        "journalctl --file=/tmp/x.journal",
        "journalctl --cursor-file=/tmp/cursor",
        "systemctl status nginx --image=/tmp/disk.img",
        "systemctl status nginx --root=/mnt",
        "systemctl status -iH root@other nginx",
        "resolvectl query -i eth0 example.com",
        "nft list ruleset -f /tmp/rules",
        "dpkg -l --admindir=/tmp/x",
        "dpkg -s nginx --root=/mnt",
        "pacman -Q --dbpath /tmp/x",
        "pacman -Qp /tmp/x.pkg",
        "pacman -Q --config /tmp/x.conf",
        "docker-compose ps --project-directory /tmp/x",
        "docker-compose -f other.yml ps",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_read_that_changes_state_on_some_systems_fails() {
    for command in [
        // busybox sets the clock from a second `+` word.
        "date -u +%F +2020.01.01-00:00:00",
        "date +%F '+2020-01-01 00:00'",
        // FreeBSD top takes kill commands from its input with `-i`.
        "echo k1234 | top -i -d2",
        "top -bi",
        "top --version",
        // FreeBSD netstat resets its counters with `-z`.
        "netstat -sz",
        "netstat -s -z",
        // A lookup by name can load a kernel module.
        "ifconfig eth0",
        "ifconfig dummy",
        "ethtool eth0",
        "ip tunnel show sit0",
        // toybox pgrep sends a signal with `-L`.
        "pgrep -L 9 nginx",
        "pgrep -fL9 nginx",
        "pgrep --signal 9 nginx",
        // OpenBSD cksum writes the checksum into a file with `-h`.
        "cksum -h /tmp/sums /etc/hosts",
        "cksum -a sha256 /etc/hosts",
        // zsh reads `<1-9>` as a pattern, so its matches become operands.
        "ifconfig -a <0-9> /dev/null",
        "hostname <1-1> /dev/null",
        "ls <-> /dev/null",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
    assert!(reads_only("date -u +%F"));
    assert!(reads_only("pgrep -fl nginx"));
    assert!(reads_only("pgrep -u root -x sshd"));
    assert!(reads_only("cksum /etc/hosts"));
    assert!(reads_only("wc -l < /etc/hosts > /dev/null"));
}

#[test]
fn the_rest_of_a_word_after_a_valued_option_is_its_value() {
    assert!(options_known(&["-k2,2n"], "r", "k", &[]));
    assert!(options_known(&["-rk2"], "r", "k", &[]));
    assert!(options_known(
        &["-r5", "--key=2", "names"],
        "r",
        "k",
        &["--key"]
    ));
    assert!(!options_known(&["-ro"], "r", "k", &[]));
    assert!(!options_known(&["-ok"], "r", "k", &[]));
    assert!(!options_known(&["--ke=2"], "r", "k", &["--key"]));
    assert!(!options_known(&["--"], "r", "k", &["--key"]));
}

#[test]
fn shell_syntax_that_hides_a_command_fails() {
    let hidden = [
        "ls\nrm x",
        "ls\r\nrm x",
        "ls\0rm x",
        "$(echo reboot)",
        "`echo reboot`",
        "ls $(rm x)",
        "ls \"$(rm x)\"",
        "ls \"`rm x`\"",
        "ls $HOME",
        "ls ${X:-y}",
        "\\rm x",
        "ls <(rm x)",
        "cat <<EOF",
        "bash <<< 'rm x'",
        "(ls)",
        "{ ls; }",
        "ls & rm x",
        "ls # note",
        "ls;",
        "| ls",
        "ls 'unclosed",
        "ls \"unclosed",
    ];
    for command in hidden {
        assert!(!reads_only(command), "should not read: {command:?}");
    }
}

#[test]
fn writes_through_a_redirect_fail() {
    let writes = [
        "ls > out",
        "ls >> ~/.bashrc",
        "ls >| out",
        "ls 2> errors",
        "ls &> /etc/passwd",
        "ls >& /etc/passwd",
        "echo x >&3",
        "cat f 1<>g",
        "ls > /dev/sda",
        "cat < $(rm x)",
        "cat < 'f'",
    ];
    for command in writes {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn heads_outside_the_list_fail() {
    let unknown = [
        "rm x",
        "/bin/ls",
        "/tmp/ls",
        "./ls",
        "X=1 ls",
        "LD_PRELOAD=./evil.so ls",
        "PATH=. ls",
        "env ls",
        "sudo ls",
        "xargs echo",
        "cat x | sh",
        "ls | bash",
        "base64 -d f | sh",
        "ls | xargs rm",
        "l? x",
        "wget http://x",
        "nc -l 1",
        "gzip f",
        "yq -i . f",
        "less f",
        "tee x",
        "unknowncmd",
    ];
    for command in unknown {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn changing_forms_of_listed_tools_fail() {
    let changes = [
        "find / -delete",
        "find . -exec rm {} ;",
        "find . -name x -execdir rm x ;",
        "find / -fprint /etc/x",
        "find . -ok rm x ;",
        "awk 'BEGIN{system(\"reboot\")}'",
        "awk '{print > \"/etc/x\"}' f",
        "awk '{print | \"sh\"}' f",
        "awk -f prog.awk f",
        "awk",
        "sed -i s/a/b/ /etc/hosts",
        "sed --in-place s/a/b/ f",
        "sed -Ei s/a/b/ f",
        "sed -n 'w /etc/x' f",
        "sed '1e rm x' f",
        "sed 's/a/b/e' f",
        "sed 's/a/b/w out' f",
        "sed '1p;2d' f",
        "sed -f script f",
        "sed",
        "sort -o /etc/passwd x",
        "sort -uo /etc/passwd x",
        "sort --output=/etc/passwd x",
        "sort --compress-program=sh x",
        "uniq a b",
        "xxd -r a b",
        "tree -o out",
        "file -C -m magic",
        "rg --pre ./run x",
        "sensors -s",
        "date -s 2020-01-01",
        "date 010100002020",
        "hostname newname",
        "hostname -F file",
        "ip link set eth0 down",
        "ip route flush table main",
        "ip netns exec ns1 rm x",
        "ip -batch file",
        "ip",
        "ifconfig eth0 down",
        "ss -K dst 1.2.3.4",
        "curl -X DELETE http://x",
        "curl -o /etc/x http://x",
        "curl -O http://x/y",
        "curl -T f http://x",
        "curl -d a=b http://x",
        "curl --data-binary @f http://x",
        "curl -F a=@f http://x",
        "curl -K cfg",
        "curl --output /etc/y https://x",
        "curl gopher://x",
        "curl -s",
        "systemctl restart nginx",
        "systemctl stop nginx",
        "systemctl daemon-reload",
        "systemctl suspend",
        "service nginx restart",
        "journalctl --vacuum-size=1M",
        "journalctl --rotate",
        "dmesg -c",
        "dmesg -C",
        "dmesg --clear",
        "crontab -r",
        "crontab newcron",
        "crontab -",
        "git checkout .",
        "git push origin main",
        "git -C /x push",
        "git fetch",
        "git config user.name x",
        "git -c core.pager=sh log",
        "git --exec-path=. status",
        "git log --output=/etc/x",
        "git branch -D main",
        "git tag v1",
        "git stash",
        "git stash drop",
        "git clean -fd",
        "git",
        "docker run alpine",
        "docker exec web rm y",
        "docker rm -f web",
        "docker system prune -f",
        "docker compose up -d",
        "docker -H tcp://x ps",
        "docker",
        "kubectl exec web -- rm y",
        "kubectl delete pod web",
        "kubectl apply -f x",
        "kubectl rollout restart deploy/web",
        "kubectl config set-context x",
        "kubectl cluster-info dump --output-directory=/x",
        "tar xf a.tar",
        "tar cf a.tar x",
        "tar tf a.tar --to-command=sh",
        "tar",
        "apt install nginx",
        "apt-get install nginx",
        "dpkg -i x.deb",
        "rpm -e x",
        "rpm -q --erase x",
        "yum history undo 3",
        "pacman -R x",
        "iptables -F",
        "iptables -A INPUT -j DROP",
        "iptables -n",
        "nft flush ruleset",
        "nft -f rules",
        "sysctl -w a=b",
        "sysctl a=b",
        "sysctl -p",
        "mount /dev/sda1 /mnt",
        "fdisk /dev/sda",
        "nginx",
        "nginx -s reload",
        "timedatectl set-time x",
        "hostnamectl set-hostname x",
        "resolvectl dns eth0 1.1.1.1",
        "ethtool -s eth0 speed 10",
        "ufw disable",
    ];
    for command in changes {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_number_before_a_redirect_stays_an_argument() {
    let kept = Ok(vec![vec!["ls".to_string(), "2".to_string()]]);
    assert_eq!(split("ls 2>/dev/null"), kept);
    assert_eq!(split("ls '2'>/dev/null"), kept);
    assert_eq!(split("ls 2 >/dev/null"), kept);
    let as_argument = [
        "uniq in 2>/dev/null",
        "uniq in '1'>/dev/null",
        "uniq in \"1\">/dev/null",
        "uniq in '0'</dev/null",
        "uniq in 10>/dev/null",
        "uniq in 99999999999>/dev/null",
        "hostname '1'>/dev/null",
        "date '0101000099'>/dev/null",
    ];
    for command in as_argument {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_number_before_a_redirect_is_also_judged_as_a_descriptor() {
    // With the number each of these is a read. sh drops the number, and
    // what is left is not.
    for command in [
        "crontab -l -u 2>/dev/null",
        "cd /var && crontab -l -u 2>/dev/null",
        "crontab -l -u 0</dev/null",
        "crontab -l -u 2>>/dev/null",
        "service 2>/dev/null status",
        "2>/dev/null",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
    // Both readings are a read.
    for command in ["ls /x 2>/dev/null", "cat f 2>/dev/null | head -5"] {
        assert!(reads_only(command), "should read: {command}");
    }
}

#[test]
fn a_character_outside_ascii_passes_only_inside_quotes() {
    // fish reads these as a space, so the word behind one is an option.
    for space in ['\u{2003}', '\u{00a0}', '\u{2028}', '\u{3000}'] {
        for command in [
            format!("sort /etc/hostname {space}-o /tmp/x"),
            format!("git log {space}--output=/tmp/x"),
            format!("dmesg {space}-C"),
        ] {
            assert_eq!(check(&command), Err(vec![NotRead::NonAscii]), "{command}");
        }
    }
    assert_eq!(check("ls caf\u{e9}"), Err(vec![NotRead::NonAscii]));
    assert!(reads_only("ls 'caf\u{e9}'"));
    assert!(reads_only("grep \"na\u{ef}ve\" /etc/motd"));
}

#[test]
fn two_backslashes_inside_single_quotes_fail() {
    assert_eq!(check("grep 'a\\\\b' f"), Err(vec![NotRead::Backslash]));
    assert!(reads_only("grep 'a\\.b' f"));
}

#[test]
fn a_second_operand_is_a_file_to_write_whatever_it_starts_with() {
    for command in ["echo x | uniq - -pwned", "uniq in out", "uniq in -c"] {
        assert!(!reads_only(command), "should not read: {command}");
    }
    for command in ["uniq -c in", "sort f | uniq -c"] {
        assert!(reads_only(command), "should read: {command}");
    }
}

#[test]
fn a_container_read_takes_only_known_options() {
    for command in [
        "podman ps --root /tmp/newroot --runroot /tmp/newrun",
        "podman info --runtime /srv/evilrt",
        "podman ps --url ssh://root@10.9.9.9/run/podman.sock",
        "podman ps --connection other",
        "docker ps -H tcp://x",
        "docker ps --",
        "kubectl get pods --kubeconfig /srv/evil.kubeconfig",
        "kubectl get pods --kubeconfig=/srv/evil.kubeconfig",
        "arch -arm64 touch x",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
    for command in [
        "docker ps -a --format '{{.Names}}'",
        "docker logs --tail 50 -f web",
        "docker logs --since=1h web",
        "podman images -q --no-trunc",
        "docker stats --no-stream",
        "docker compose logs --tail 20 web",
    ] {
        assert!(reads_only(command), "should read: {command}");
    }
}

#[test]
fn a_remote_option_cut_short_is_still_a_remote_option() {
    for command in [
        "systemctl status --hos=root@10.9.9.9 sshd",
        "systemctl status --mach=web sshd",
        "systemctl status --host root@10.9.9.9 sshd",
    ] {
        assert!(!reads_only(command), "should not read: {command}");
    }
    assert!(reads_only("systemctl status sshd"));
}

#[test]
fn redirects_that_shells_read_differently_fail() {
    let mixed = [
        "ls 2>&1",
        "ls >&2",
        "echo data >&2",
        "ls &> /dev/null",
        "ls &>> /dev/null",
        "echo &>/dev/null touch m",
    ];
    for command in mixed {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_quote_that_ends_on_a_backslash_fails() {
    assert!(!reads_only("echo 'a\\' 'b; id; echo \\' ''"));
    assert!(reads_only("grep 'a\\|b' file"));
}

#[test]
fn builtins_that_evaluate_their_arguments_fail() {
    for command in ["test -v x", "[ -f x ]", "printf x", "printf -v y x"] {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn quotes_join_into_one_word() {
    assert_eq!(
        split("echo 'a b'\"c d\"e ''"),
        Ok(vec![vec![
            "echo".to_string(),
            "a bc de".to_string(),
            String::new()
        ]])
    );
}

#[test]
fn the_error_names_the_part_that_is_not_a_read() {
    let on_list = |name: &str| NotRead::Form(name.to_string());
    let off_list = |name: &str| NotRead::Command(name.to_string());
    let cases = [
        ("ls\nrm x", NotRead::LineBreak),
        ("ls $HOME", NotRead::Expansion),
        ("ls \"$HOME\"", NotRead::Expansion),
        ("ls `pwd`", NotRead::Expansion),
        ("ls a\\ b", NotRead::Backslash),
        ("ls \"a\\b\"", NotRead::Backslash),
        ("(ls)", NotRead::Group),
        ("ls & df", NotRead::Background),
        ("ls # all", NotRead::Comment),
        ("ls 2>&1", NotRead::Redirect),
        ("ls &> /dev/null", NotRead::Redirect),
        ("ls > out", NotRead::Redirect),
        ("cat << EOF", NotRead::Redirect),
        ("ls 'open", NotRead::Quote),
        ("ls |", NotRead::Empty),
        ("", NotRead::Empty),
        ("printf x", off_list("printf")),
        ("df -h | sudo tee x", off_list("sudo")),
        ("/bin/ls", off_list("/bin/ls")),
        ("git push", off_list("git")),
        ("docker rm web", on_list("docker")),
        ("ps aux | sort -o out", on_list("sort")),
    ];
    for (command, reason) in cases {
        assert_eq!(check(command), Err(vec![reason]), "{command:?}");
    }
    assert_eq!(check("df -h | sort -k2"), Ok(()));
}

#[test]
fn an_output_file_in_any_spelling_fails() {
    let writes = [
        "uniq - /etc/passwd",
        "uniq -- in -x",
        "xxd - out",
        "xxd --r in",
        "xxd -revert in",
        "sort --out=/etc/passwd x",
        "sort --o /etc/passwd x",
        "sort --co=sh -S 1K x",
        "ss -D /etc/passwd",
        "ss --diag=/etc/passwd",
        "ss --k dst 1.2.3.4",
        "ss --ki dst 1.2.3.4",
        "file --comp -m magic",
        "sensors --s",
        "sensors --se",
        "tree -R -H base -L 1",
        "docker compose config -o out.yml",
        "docker compose config",
        "docker-compose config --output out.yml",
        "podman ps --cpu-profile=/etc/passwd",
        "podman images --memory-profile=/etc/passwd",
        "kubectl get pods --profile=cpu --profile-output=/etc/passwd",
        "kubectl get pods --cache-dir=/etc",
        "kubectl get --raw /api/v1/proxy/x",
        "lsof -Db /etc/passwd",
        "tar tf host:archive.tar",
    ];
    for command in writes {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn arguments_past_the_first_word_are_judged_too() {
    let hidden = [
        "nft list ruleset ';' destroy table inet filter",
        "nft 'list' 'ruleset; flush ruleset'",
        "apt list -o Dir::Cache::pkgcache=/etc/passwd",
        "apt-cache policy -o Dir::Cache=/x nginx",
        "apt-cache show -p /etc/passwd nginx",
        "yum list --setopt=logdir=/etc",
        "dnf info --installroot=/x nginx",
        "apk list -U",
        "snap list --all",
        "rpm -qE '%(id)'",
        "rpm -qaD '_dbpath %(id)'",
        "service ../../usr/sbin/useradd status",
        "service /usr/sbin/useradd status",
        "service -x status",
        "systemctl status nginx -H root@other",
        "systemctl status --host=root@other nginx",
        "hostnamectl status -H root@other",
        "timedatectl status -M box",
        "loginctl list-sessions --machine=box",
        "iptables -t nat -L",
        "iptables --table nat --list",
        "lspci -xxx",
        "ping -f 10.0.0.1",
        "curl http://localhost:8080/manager/text/undeploy",
        "curl -sS http://localhost:9200/_cluster/health",
        "nginx -t",
        "locate -u",
    ];
    for command in hidden {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_wildcard_passes_only_where_the_arguments_are_free() {
    let wildcard = |name: &str| Err(vec![NotRead::Wildcard(name.to_string())]);
    assert_eq!(check("ls *.log"), Ok(()));
    assert_eq!(check("cat conf[12] | grep x"), Ok(()));
    assert_eq!(check("grep -r listen '*.conf'"), Ok(()));
    assert_eq!(check("sort *"), wildcard("sort"));
    assert_eq!(check("uniq /srv/app/conf[12]"), wildcard("uniq"));
    assert_eq!(check("file *"), wildcard("file"));
    assert_eq!(check("journalctl -u ngin?"), wildcard("journalctl"));
    assert_eq!(check("ls | sort *"), wildcard("sort"));
}

#[test]
fn characters_that_some_shells_rewrite_fail() {
    let history = Err(vec![NotRead::History]);
    assert_eq!(
        check("echo -o /etc/passwd ; sort !#:1-2 /dev/null"),
        history
    );
    assert_eq!(check("ls \"a!b\""), history);
    assert_eq!(check("ls /x ^/etc/passwd"), history);
    assert_eq!(check("grep ^root /etc/passwd"), history);
    assert_eq!(check("grep '^root' /etc/passwd"), Ok(()));
    // tcsh expands history inside single quotes and in a redirect target.
    assert_eq!(check("sed -n '3!p' f"), history);
    assert_eq!(check("echo 'x;touch /tmp/p;' '!#:1'"), history);
    assert!(!reads_only("cat <a!b"));
    assert_eq!(check("crontab -u root#x -l"), Err(vec![NotRead::Comment]));
}

#[test]
fn positionals_count_a_lone_dash_and_everything_after_two() {
    assert_eq!(positionals(&["-c", "in", "-"]), vec!["in", "-"]);
    assert_eq!(
        positionals(&["in", "--", "-x", "--y"]),
        vec!["in", "-x", "--y"]
    );
    assert!(no_options(&["a", "b"]));
    assert!(!no_options(&["a", "--", "b"]));
    assert!(only_options(
        &["list", "--installed", "nginx"],
        &["--installed"]
    ));
    assert!(!only_options(&["list", "-o", "x"], &["--installed"]));
}

#[test]
fn every_refused_part_is_named_at_once() {
    let off_list = |name: &str| NotRead::Command(name.to_string());
    assert_eq!(
        check("df -h 2>&1 && test -f x && printf 'present'"),
        Err(vec![
            NotRead::Redirect,
            off_list("test"),
            off_list("printf")
        ])
    );
    assert_eq!(
        check("ls > a | tee b > c ; tee d"),
        Err(vec![NotRead::Redirect, off_list("tee")])
    );
    // Syntax that hides a command ends the parse.
    assert_eq!(
        check("ls > out ; printf $(id)"),
        Err(vec![NotRead::Redirect, NotRead::Expansion])
    );
}

#[test]
fn a_certificate_is_read_from_a_file_a_pipe_or_a_service() {
    let reads = [
        "openssl x509 -in /etc/ssl/certs/site.pem -noout -enddate",
        "openssl x509 -noout -subject -issuer -dates -in site.pem",
        "openssl x509 -checkend 2592000 -noout -in site.pem",
        "openssl x509 -noout -ext subjectAltName -in site.pem",
        "openssl x509 -noout -fingerprint -sha256 < site.pem",
        "cat site.pem | openssl x509 -noout -text",
        "openssl s_client -connect localhost:443",
        "openssl s_client -connect 10.0.0.5:443 -servername example.com < /dev/null 2>/dev/null | openssl x509 -noout -enddate",
        "openssl s_client -starttls smtp -connect mail.example.com:587 -showcerts",
        "uptime; openssl s_client -connect localhost:443",
        "ls x || openssl s_client -connect localhost:443",
        "cat x | wc -l && openssl s_client -connect localhost:443",
    ];
    for command in reads {
        assert!(reads_only(command), "should read: {command}");
    }
}

#[test]
fn other_uses_of_openssl_fail() {
    let changes = [
        "openssl",
        "openssl version -config x",
        "openssl verify -CAfile http://10.0.0.5/a site.pem",
        "openssl verify -engine x site.pem",
        "openssl req -noout -text",
        "openssl req -in a -out b",
        "openssl crl -in a -out b",
        "openssl x509 -in a -ext -out -noout",
        "openssl s_client -connect localhost:443 -quiet",
        "openssl s_client -connect localhost:443 -ign_eof",
        "openssl enc -d -in a -out b",
        "openssl req -new -key a",
        "openssl x509 -in a -out b",
        "openssl x509 -in a -noout -out b",
        "openssl x509 -in a -signkey k",
        "openssl x509 -in a -CAcreateserial",
        "openssl x509 -in a -engine x",
        "openssl x509 -in a -provider x",
        "openssl x509 -in a -passin file:x",
        "openssl x509 -in http://10.0.0.5/a -noout",
        "openssl x509 -in",
        "openssl x509 -in *.pem -noout",
        "openssl x509 -noout a",
        "openssl s_client",
        "openssl s_client localhost:443",
        "openssl s_client -connect",
        "openssl s_client -connect -keylogfile",
        "openssl s_client -connect localhost:443 -keylogfile x",
        "openssl s_client -connect localhost:443 -sess_out x",
        "openssl s_client -connect localhost:443 -msgfile x",
        "openssl s_client -connect localhost:443 -proxy x:1",
        "openssl s_client -connect localhost:443 -cert x",
        "openssl s_client -connect localhost:443 -config x",
    ];
    for command in changes {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn a_tls_client_gets_no_input_to_send() {
    let sends = [
        "echo x | openssl s_client -connect localhost:443",
        "cat /etc/hosts | openssl s_client -connect localhost:443",
        "openssl s_client -connect localhost:443 < /etc/hosts",
        "openssl s_client < /etc/hosts -connect localhost:443",
        "openssl s_client -connect localhost:443 < /dev/null < /etc/hosts",
        "openssl s_client -connect localhost:443 < /etc/hosts < /dev/null",
        "openssl s_client -connect localhost:443 0< /etc/hosts",
        "openssl s_client -connect localhost:443 < /dev/nullx",
        "openssl s_client -connect localhost:443 < /dev/null/../hosts",
        "< /etc/hosts openssl s_client -connect localhost:443",
        "uptime; echo x | openssl s_client -connect localhost:443",
        "cat a || cat b | openssl s_client -connect localhost:443",
    ];
    for command in sends {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

#[test]
fn each_operator_starts_a_stage() {
    let split = split("a | b || c && d ; e").unwrap();
    assert_eq!(split.len(), 5);
}
