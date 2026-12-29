#!/bin/bash
# The VM may reach the internet, but not the PC that hosts it and not the local network.
command -v iptables >/dev/null || exit 0   # before the first ./setup.sh there is no VM either
for try in $(seq 60); do iptables -L DOCKER-USER -n >/dev/null 2>&1 && break; sleep 1; done
iptables -C DOCKER-USER -i lab0 -d 10.0.0.0/8 -j DROP 2>/dev/null && exit 0
for net in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 100.64.0.0/10; do iptables -I DOCKER-USER -i lab0 -d $net -j DROP; done
iptables -I DOCKER-USER -i lab0 -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
iptables -I INPUT -i lab0 -j DROP
iptables -I INPUT -i lab0 -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
