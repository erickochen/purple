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
        "awk '{print $1}' /var/log/nginx/access.log | sort | uniq -c",
        "awk -F: '{print $1}' /etc/passwd",
        "sed -n 1,20p /etc/hosts",
        "sed -n '/server/p' nginx.conf",
        "sed 's/a/b/g' file",
        "sed -E -e 's|/old|/new|' file",
        "find /var/log -name '*.log' -mtime -1",
        "date",
        "date +%s",
        "date -u --iso-8601=seconds",
        "hostname",
        "hostname -f",
        "ip addr",
        "ip -br addr show",
        "ip route get 1.1.1.1",
        "ifconfig",
        "ifconfig eth0",
        "ss -tlnp",
        "ping -c 3 10.0.0.1",
        "lsof -i :443",
        "lspci -v",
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
        "dmesg -T",
        "crontab -l",
        "git status",
        "git -C /srv/app log --oneline -n 5",
        "git diff HEAD~1",
        "git branch -a",
        "git remote -v",
        "git config --get user.name",
        "docker ps -a",
        "docker logs --tail 50 web",
        "docker inspect web",
        "docker compose ps",
        "docker container ls",
        "podman images",
        "kubectl get pods -A",
        "kubectl describe pod web",
        "kubectl config current-context",
        "tar tzf backup.tgz",
        "apt list --installed",
        "apt-cache policy nginx",
        "dpkg -l",
        "rpm -qa",
        "yum list installed",
        "pacman -Q",
        "iptables -L -n -v",
        "iptables -S",
        "nft list ruleset",
        "sysctl -a",
        "sysctl net.ipv4.ip_forward",
        "mount",
        "fdisk -l",
        "timedatectl",
        "ethtool eth0",
        "echo 'rm -rf /'",
        "echo \"; rm x\"",
        "ls 'a;b'",
    ];
    for command in reads {
        assert!(reads_only(command), "should read: {command}");
    }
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
        "openssl x509 -in a -out b",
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
        "systemctl",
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
        "xxd in '1'>/dev/null",
        "git branch '1'>/dev/null",
        "git tag '1'>/dev/null",
        "hostname '1'>/dev/null",
        "date '0101000099'>/dev/null",
    ];
    for command in as_argument {
        assert!(!reads_only(command), "should not read: {command}");
    }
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
        ("git push", on_list("git")),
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
    assert_eq!(check("find . -name '*.log'"), Ok(()));
    assert_eq!(check("sort *"), wildcard("sort"));
    assert_eq!(check("uniq /srv/app/conf[12]"), wildcard("uniq"));
    assert_eq!(check("tar tf a.tar *"), wildcard("tar"));
    assert_eq!(check("git log -- src/?.rs"), wildcard("git"));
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
    assert_eq!(check("sed -n '3!p' f"), Ok(()));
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
fn each_operator_starts_a_stage() {
    let split = split("a | b || c && d ; e").unwrap();
    assert_eq!(split.len(), 5);
}

#[test]
fn sed_addresses_are_recognized() {
    for script in [
        "p", "5p", "$p", "1,5p", "5,$d", "/a/,/b/p", "/a\\/b/d", "3!d", "10q",
    ] {
        assert!(sed_script_reads(script), "should read: {script}");
    }
    for script in [
        "", "w f", "e", "/open", "1,/open", "s", "s/a", "s/a/b", "sxaxbxe",
    ] {
        assert!(!sed_script_reads(script), "should not read: {script}");
    }
}
