use std::ffi::OsStr;
use std::thread;
use std::time::{Duration, Instant};

use gio::prelude::CancellableExt;
use glib::variant::{ObjectPath, ToVariant};

const SECRET_SERVICE: &str = "org.freedesktop.secrets";
const KDE_COMPAT: &str = "org.kde.secretservicecompat";
const DBUS: &str = "org.freedesktop.DBus";
const SECRET_PATH: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const CALL_TIMEOUT_MS: i32 = 1000;

fn daemon_call(
    bus: &gio::DBusConnection,
    method: &str,
    args: Option<&glib::Variant>,
    cancelled: &gio::Cancellable,
) -> Option<glib::Variant> {
    bus.call_sync(
        Some(DBUS),
        "/org/freedesktop/DBus",
        DBUS,
        method,
        args,
        None,
        gio::DBusCallFlags::NONE,
        CALL_TIMEOUT_MS,
        Some(cancelled),
    )
    .ok()
}

pub(super) fn needs_setup(cancelled: &gio::Cancellable) -> Option<bool> {
    let bus = gio::bus_get_sync(gio::BusType::Session, Some(cancelled)).ok()?;
    let owner = |name: &str| {
        daemon_call(&bus, "GetNameOwner", Some(&(name,).to_variant()), cancelled)
            .and_then(|reply| reply.get::<(String,)>())
            .map(|(owner,)| owner)
    };
    let secret_owner = owner(SECRET_SERVICE)?;
    if secret_owner != owner(KDE_COMPAT)? {
        return Some(false);
    }

    let call = |interface, method, args: glib::Variant| {
        bus.call_sync(
            Some(&secret_owner),
            SECRET_PATH,
            interface,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            CALL_TIMEOUT_MS,
            Some(cancelled),
        )
        .ok()
    };
    let (alias,) = call(SERVICE, "ReadAlias", ("default",).to_variant())?.get::<(ObjectPath,)>()?;
    if alias.as_str() != "/" {
        return Some(false);
    }
    let (collections,) = call(
        "org.freedesktop.DBus.Properties",
        "Get",
        (SERVICE, "Collections").to_variant(),
    )?
    .get::<(glib::Variant,)>()?;
    Some(collections.get::<Vec<ObjectPath>>()?.is_empty())
}

pub(super) fn start_if_needed(cancelled: &gio::Cancellable) -> Option<()> {
    let bus = gio::bus_get_sync(gio::BusType::Session, Some(cancelled)).ok()?;
    let call = |method, args| daemon_call(&bus, method, args, cancelled);
    let name = (SECRET_SERVICE,).to_variant();
    let has_owner = || {
        call("NameHasOwner", Some(&name))
            .and_then(|reply| reply.get::<(bool,)>())
            .map(|(owned,)| owned)
    };
    if has_owner()? {
        return Some(());
    }
    let (services,) = call("ListActivatableNames", None)?.get::<(Vec<String>,)>()?;
    if services.iter().any(|name| name == SECRET_SERVICE)
        || !services.iter().any(|name| name == KDE_COMPAT)
    {
        return Some(());
    }

    let mut command = Vec::new();
    if crate::launch::launched_by_steam() {
        // Steam tracks descendants until exit. The wallet belongs to the user session.
        command.extend([
            "/usr/bin/systemd-run",
            "--user",
            "--quiet",
            "--collect",
            "--expand-environment=no",
        ]);
        for option in [
            "--setenv=DISPLAY",
            "--setenv=XAUTHORITY",
            "--setenv=WAYLAND_DISPLAY",
            "--setenv=QT_QPA_PLATFORM",
        ] {
            if std::env::var_os(option.strip_prefix("--setenv=")?).is_some() {
                command.push(option);
            }
        }
    }
    command.push("/usr/bin/ksecretd");
    let args: Vec<_> = command.into_iter().map(OsStr::new).collect();
    let wallet = gio::Subprocess::newv(
        &args,
        gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    while !cancelled.is_cancelled() && Instant::now() < deadline {
        if has_owner() == Some(true) {
            return Some(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    if !crate::launch::launched_by_steam() {
        wallet.force_exit();
    }
    None
}
