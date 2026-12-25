//! Containers that wait and run one process after another (ADR 012). Nothing of a process may be left when
//! the next one starts.

use serde::Deserialize;

use super::compose::Service;
use super::{HarnessError, docker};

/// Kills everything but the container's first process and this shell, then lists what could carry state over.
/// It uses only what every shell has built in, `ls`, `cat` and `sleep`.
const WIPE: &str = r#"
left() {
  alive= zombies=0
  for p in /proc/[0-9]*; do
    n=${p#/proc/}
    [ "$n" = 1 ] || [ "$n" = "$$" ] && continue
    read -r line 2>/dev/null <"$p/stat" || continue
    state=${line##*) }
    case $state in Z*|X*) zombies=$((zombies + 1)) ;; *) alive="$alive $n" ;; esac
  done
}
tries=0
while kill -9 -1 2>/dev/null; left; [ -n "$alive" ] && [ $tries -lt 40 ]; do tries=$((tries + 1)); sleep 0.05; done
echo "$zombies"
echo "alive:$alive"
ls -AR /dev && cat /proc/sysvipc/msg /proc/sysvipc/sem /proc/sysvipc/shm
"#;
/// Lists the living processes without touching them.
const LOOK: &str = r#"
for p in /proc/[0-9]*; do
  n=${p#/proc/}
  [ "$n" = 1 ] || [ "$n" = "$$" ] && continue
  read -r line 2>/dev/null <"$p/stat" || continue
  state=${line##*) }
  case $state in Z*|X*) ;; *) echo "$n" ;; esac
done
"#;
/// Finished processes that nobody collected count towards the limit of 256.
const MOST_ZOMBIES: u32 = 64;

/// What an image says about how it starts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ImageConfig {
    entrypoint: Option<Vec<String>>,
    cmd: Option<Vec<String>>,
    volumes: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The image's settings, if this service can't write anywhere that outlives a process unseen.
pub fn config_if_reusable(
    service: &Service,
    image: &str,
) -> Result<Option<ImageConfig>, HarnessError> {
    if !service.read_only || !service.tmpfs.is_empty() {
        return Ok(None);
    }
    let stage = "reading an image";
    let args = ["image", "inspect", "--format", "{{json .Config}}", image];
    let text = docker::ok(stage, image, &args, docker::QUICK)?;
    let config: ImageConfig =
        serde_json::from_str(&text).map_err(|e| HarnessError::failed(stage, image, e))?;
    let has_volumes = config.volumes.as_ref().is_some_and(|v| !v.is_empty());
    Ok((!has_volumes).then_some(config))
}

/// The whole command line. `docker run` puts it together itself, but `docker exec` doesn't.
pub fn command_line(
    service: &Service,
    image: &ImageConfig,
    command: Option<&[String]>,
) -> Vec<String> {
    let entrypoint = service.entrypoint.as_ref().or(image.entrypoint.as_ref());
    // An entrypoint of the Compose file also switches off the image's own command.
    let default = image.cmd.as_ref().filter(|_| service.entrypoint.is_none());
    let command = command
        .or(service.command.as_deref())
        .or(default.map(Vec::as_slice));
    [entrypoint.map(Vec::as_slice), command]
        .into_iter()
        .flatten()
        .flatten()
        .cloned()
        .collect()
}

/// The service, but only waiting.
pub fn waiting(service: &Service) -> Service {
    Service {
        entrypoint: Some(vec!["sleep".into()]),
        command: Some(vec!["infinity".into()]),
        ..service.clone()
    }
}

/// Ends every process in the container. Returns what is left, or `None` if the container must not be used again.
pub fn wipe(container: &str) -> Result<Option<String>, HarnessError> {
    let args = ["exec", "--user", "0", container, "sh", "-c", WIPE];
    let output = docker::run(&args, &[], docker::QUICK)
        .map_err(|e| docker::error("wiping a container", container, e))?;
    let (zombies, left) = output.stdout.split_once('\n').unwrap_or_default();
    let usable = output.code == Some(0)
        && zombies.parse::<u32>().is_ok_and(|z| z <= MOST_ZOMBIES)
        && left.starts_with("alive:\n");
    Ok(usable.then(|| left.to_string()))
}

/// Whether any process but the waiting one is alive.
pub fn is_busy(container: &str) -> Result<bool, HarnessError> {
    let args = ["exec", "--user", "0", container, "sh", "-c", LOOK];
    Ok(
        !docker::ok("looking into a container", container, &args, docker::QUICK)?
            .trim()
            .is_empty(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn command_lines_follow_docker() {
        let image = ImageConfig {
            entrypoint: Some(words("enter")),
            cmd: Some(words("default x")),
            volumes: None,
        };
        let mut service = Service {
            source: super::super::compose::Source::Image("i".into()),
            command: None,
            entrypoint: None,
            environment: Default::default(),
            working_dir: None,
            user: None,
            tmpfs: vec![],
            read_only: true,
        };
        let line =
            |s: &Service, command: Option<&[String]>| command_line(s, &image, command).join(" ");
        assert_eq!(line(&service, None), "enter default x");
        assert_eq!(line(&service, Some(&words("mine"))), "enter mine");
        service.command = Some(words("compose"));
        assert_eq!(line(&service, None), "enter compose");
        service.entrypoint = Some(words("other -a"));
        service.command = None;
        assert_eq!(line(&service, None), "other -a");
        assert_eq!(line(&service, Some(&words("mine"))), "other -a mine");
    }
}
