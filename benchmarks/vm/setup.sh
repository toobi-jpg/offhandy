#!/bin/bash
# Makes the closed test VM. Run it once as root in a WSL distro of its own that has /dev/kvm.
#   ./setup.sh wsl     first, in WSL only: takes the drives and programs of Windows away from this distro. Restart it afterwards (wsl --shutdown)
#   ./setup.sh         packages, downloads, password and token, and the start of the VM. Windows needs about half an hour to install itself
#   ./setup.sh keep    when vmrun.py wait has answered: keeps the clean disk as it is and starts the VM again. From then on the runner in it has the rights of a normal user
#   ./setup.sh reset   back to the clean disk
#   ./setup.sh second  after keep: copies the VM as it is now, with the tools in it, and starts both. The second one has the ports 7778 and 8007
set -euo pipefail
cd "$(dirname "$0")"

vm() { docker compose --env-file secret/env "$@"; }
# The clean disk stays as it is. What the VM changes goes to a new one in "storage", which holds only that
layer() {
    rm -rf storage; mkdir storage; cp clean/windows.* storage/
    docker run --rm --entrypoint qemu-img -v "$PWD/storage:/storage" -v "$PWD/clean:/clean:ro" dockurr/windows:6.06 create -q -f qcow2 -F raw -b /clean/data.img /storage/data.qcow2
}

case "${1:-}" in
wsl)
    printf '[boot]\nsystemd=true\ncommand=%s/firewall.sh\n[automount]\nenabled=false\n[interop]\nenabled=false\nappendWindowsPath=false\n' "$PWD" > /etc/wsl.conf ;;
keep)
    rmdir clean; vm stop; mv storage clean; layer; ./firewall.sh; vm up -d ;;   # rmdir: only the first time, when it is still empty
reset)
    vm stop; layer; ./firewall.sh; vm up -d ;;
second)
    vm --profile second stop; rm -rf storage-2; cp -r storage storage-2; ./firewall.sh; vm --profile second up -d ;;
"")
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q && apt-get install -qy docker.io docker-compose-v2 curl iptables openssl
    get() { [ -f "oem/$1" ] || curl -fL -o "oem/$1" "$3"; echo "$2  oem/$1" | sha256sum -c; }
    get node.msi 23756b66f3818ec4a8eeb205eb7088c9559b126444cb1f63351bbe9dce78ff82 https://nodejs.org/dist/v26.15.1/node-v26.15.1-x64.msi
    get python.exe 67b5635e80ea51072b87941312d00ec8927c4db9ba18938f7ad2d27b328b95fb https://www.python.org/ftp/python/3.12.10/python-3.12.10-amd64.exe
    [ -f oem/chrome.msi ] || curl -fL -o oem/chrome.msi https://dl.google.com/chrome/install/googlechromestandaloneenterprise64.msi   # always the newest: Google keeps no old ones
    mkdir -p secret storage clean; chmod 700 secret
    [ -f secret/token ] || { openssl rand -hex 12 > secret/token; echo "VM_PASSWORD=$(openssl rand -hex 12)" > secret/env; }
    cp secret/token oem/token
    ./firewall.sh; vm up -d ;;
*) sed -n '2,8p' "$0"; exit 1 ;;
esac
