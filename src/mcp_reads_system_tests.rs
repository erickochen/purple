use super::super::{NotRead, check, reads_only};

/// The reading forms of `mcp_reads_system.rs`.
#[test]
fn updates_memory_disks_and_services_are_read_on_every_system() {
    let reads = [
        "openssl version -a",
        "openssl verify -CAfile ca.pem site.pem",
        "openssl req -in site.csr -noout -text",
        "openssl crl -in list.pem -noout -nextupdate",
        "openssl x509 -inform der -in a.der -noout -fingerprint -sha1",
        "openssl s_client -connect '[::1]:443' -tls1_3 -brief",
        "dnf check-update -q",
        "dnf list --upgrades",
        "dnf updateinfo list --security",
        "dnf needs-restarting -r",
        "yum check-update",
        "needs-restarting -r",
        "needs-restarting -s",
        "zypper lu",
        "zypper -n --no-refresh list-patches",
        "zypper needs-rebooting",
        "zypper se vim",
        "apk list -u",
        "apk version",
        "apt-mark showhold",
        "softwareupdate -l",
        "softwareupdate --history",
        "pkg info",
        "pkg version -vL=",
        "pkg audit -q",
        "pkg_info -q",
        "syspatch -c",
        "vm_stat",
        "memory_pressure",
        "sw_vers -productVersion",
        "swapinfo -h",
        "freebsd-version -k",
        "lsb_release -a",
        "getenforce",
        "sestatus",
        "top -l 1 -n 5 -o mem",
        "zpool status -v",
        "zpool list -o name,health",
        "zfs list -t snapshot",
        "zfs get compression tank",
        "smartctl -H /dev/sda",
        "smartctl -a -d sat /dev/sda",
        "smartctl --scan",
        "diskutil list",
        "diskutil info disk0",
        "diskutil apfs list",
        "system_profiler SPHardwareDataType",
        "launchctl list",
        "launchctl print system/com.openssh.sshd",
        "rcctl check sshd",
        "rcctl ls failed",
        "rc-status -a",
        "service -e",
        "service -l",
        "sockstat -4l",
        "firewall-cmd --state",
        "firewall-cmd --permanent --zone=public --list-all",
        "/usr/bin/log show --last 1h --style compact --predicate 'process == \"sshd\"'",
        "/usr/bin/log show --last 1h --predicate 'eventMessage CONTAINS[c] \"error\"'",
        "pkg info -g 'py*'",
        "zpool status '$X'",
        "dnf -q check-update",
        "swapctl -l",
        "rc-status --servicelist",
        "system_profiler SPHardwareDataType -detailLevel mini",
        "top -l 1 -s 0",
        "pkg version -vRL=",
        "dig +short example.com MX",
        "dig @10.0.0.1 -x 10.0.0.5",
    ];
    for command in reads {
        assert!(reads_only(command), "should read: {command}");
        let impact = crate::snippet_impact::analyze_command(command);
        assert!(impact.findings.is_empty(), "no finding: {command}");
    }
}

#[test]
fn the_changing_forms_of_the_same_tools_fail() {
    let changes = [
        "dnf install vim",
        "dnf upgrade",
        "dnf check-update --setopt=x=y",
        "dnf needs-restarting -r --setopt=x=y",
        "needs-restarting -r --config=x",
        "zypper",
        "zypper up",
        "zypper patch",
        "zypper lr -e x",
        "zypper --root x lu",
        "zypper -n",
        "apk list --root x",
        "apk add vim",
        "apk upgrade",
        "apt-mark hold vim",
        "apt-mark showhold -o x=y",
        "softwareupdate -i -a",
        "softwareupdate",
        "softwareupdate -l -i",
        "pkg",
        "pkg install vim",
        "pkg audit -F",
        "pkg audit -qF",
        "pkg -o x=y info",
        "pkg_info -Q vim",
        "syspatch",
        "syspatch -r",
        "memory_pressure -l critical",
        "memory_pressure -S",
        "zpool",
        "zpool scrub tank",
        "zpool status -c x",
        "zpool status -vc x",
        "zfs set compression=on tank",
        "zfs destroy tank/a",
        "smartctl -t long /dev/sda",
        "smartctl -s off /dev/sda",
        "smartctl -Ht long /dev/sda",
        "diskutil",
        "diskutil eraseDisk APFS x disk2",
        "diskutil apfs deleteVolume disk2",
        "swapctl",
        "swapctl -A",
        "swapctl -d /dev/sd0b",
        "dnf -q install vim",
        "dnf -q",
        "launchctl",
        "launchctl unload x",
        "launchctl kickstart system/x",
        "rcctl restart sshd",
        "rcctl set sshd flags x",
        "rc-status --format ini",
        "service -R",
        "service -e -R",
        "firewall-cmd",
        "firewall-cmd --reload",
        "firewall-cmd --add-port=80/tcp",
        "firewall-cmd --zone=public --remove-service=ssh",
        "firewall-cmd --state --set-default-zone=x",
        "log show --last 1h",
        "/usr/bin/log show",
        "/usr/bin/log erase --all",
        "/usr/bin/log collect --last 1h",
        "/usr/bin/log stream",
        "/usr/bin/log config --mode level:debug",
        "/usr/bin/log show --last 1h --archive x",
        "dig -f /etc/hosts",
        "dig -4f /etc/hosts @10.0.0.1",
        "dig -k x example.com",
    ];
    for command in changes {
        assert!(!reads_only(command), "should not read: {command}");
    }
}

/// The impact card calls a command a read only when it can see all of it.
#[test]
fn a_command_that_is_not_written_out_keeps_its_unknown_effect() {
    for command in [
        "echo x | xargs zpool status",
        "zpool status $X",
        "zpool status \"$X\"",
        "zpool status {a,b}",
        "zpool status $(cat x)",
        "zpool status \\x2dc a",
        "zpool status < $X",
        "zpool status `cat x`",
        "env zpool status",
        "X=y zpool status",
        "/tmp/bin/zpool status",
        "smartctl -a /dev/sd?",
        "pkg info *",
    ] {
        let impact = crate::snippet_impact::analyze_command(command);
        assert!(!impact.findings.is_empty(), "a finding: {command}");
    }
}

#[test]
fn a_tls_client_may_follow_a_command_that_says_nothing() {
    for silent in ["true", "echo", "echo Q"] {
        let command = format!(
            "{silent} | openssl s_client -connect localhost:443 2>/dev/null | openssl x509 -noout -dates"
        );
        assert!(reads_only(&command), "should read: {command}");
    }
    let command = "echo x | openssl s_client -connect localhost:443";
    assert_eq!(
        check(command),
        Err(vec![NotRead::Fed("openssl".to_string())])
    );
}
