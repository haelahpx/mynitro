#!/bin/bash
# Sekali jalan (pakai sudo): pasang helper, izin tanpa password, driver otomatis saat boot.
set -e
D="$(cd "$(dirname "$0")" && pwd)"
install -m 0755 -o root -g root "$D/kipas-nitro-helper" /usr/local/bin/kipas-nitro-helper
cat > /usr/share/polkit-1/actions/local.kipas-nitro.policy <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE policyconfig PUBLIC "-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN" "http://www.freedesktop.org/standards/PolicyKit/1/policyconfig.dtd">
<policyconfig><action id="local.kipas-nitro.set"><description>Atur kipas laptop</description><message>Atur kipas laptop</message>
<defaults><allow_any>no</allow_any><allow_inactive>no</allow_inactive><allow_active>yes</allow_active></defaults>
<annotate key="org.freedesktop.policykit.exec.path">/usr/local/bin/kipas-nitro-helper</annotate></action></policyconfig>
P
echo linuwu_sense > /etc/modules-load.d/linuwu_sense.conf
echo "SETUP OK"
