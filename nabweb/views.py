import abc
import asyncio
import base64
import datetime
import os
import platform
import pwd
import re
import subprocess

from django.apps import apps
from django.conf import settings
from django.core.cache import cache
from django.http import JsonResponse
from django.shortcuts import render
from django.utils import translation
from django.utils.translation import to_language, to_locale
from django.views.generic import View

from nabcommon import hardware, services
from nabd.i18n import Config

COMMAND_TIMEOUT_S = 60


def command_status(command):
    """Exit status of a command (-1 if it cannot run or is too long)."""
    try:
        return subprocess.run(
            command,
            capture_output=True,
            check=False,
            timeout=COMMAND_TIMEOUT_S,
        ).returncode
    except (OSError, subprocess.SubprocessError):
        return -1


def command_output(command):
    """Output of a command, or "" if it fails."""
    try:
        result = subprocess.run(
            command,
            capture_output=True,
            text=True,
            check=False,
            timeout=COMMAND_TIMEOUT_S,
        )
    except (OSError, subprocess.SubprocessError):
        return ""
    return result.stdout.strip() if result.returncode == 0 else ""


class BaseView(View, metaclass=abc.ABCMeta):
    @abc.abstractmethod
    def template_name(self):
        pass

    GESTALT_TIMEOUT_S = 1.0

    @classmethod
    def query_gestalt(cls):
        try:
            result = services.nabd_request(
                {"type": "gestalt"}, cls.GESTALT_TIMEOUT_S
            )
        except services.NabdError as error:
            return {"status": "error", "message": str(error)}
        return {"status": "ok", "result": result}

    def get_locales(self):
        config = Config.load()
        return [
            (to_locale(lang), name, to_locale(lang) == config.locale)
            for (lang, name) in settings.LANGUAGES
        ]

    def get_context(self):
        user_locale = Config.load().locale
        locales = self.get_locales()
        return {"current_locale": user_locale, "locales": locales}

    def get(self, request, *args, **kwargs):
        context = self.get_context()
        return render(request, self.template_name(), context=context)

    @staticmethod
    def get_services(page):
        services = []
        for config in apps.get_app_configs():
            if hasattr(config.module, "NABAZTAG_SERVICE_PRIORITY"):
                service_page = "services"
                if hasattr(config.module, "NABAZTAG_SERVICE_PAGE"):
                    service_page = config.module.NABAZTAG_SERVICE_PAGE
                if service_page == page:
                    services.append(
                        {
                            "priority": (
                                config.module.NABAZTAG_SERVICE_PRIORITY
                            ),
                            "name": config.name,
                        }
                    )
        services_sorted = sorted(services, key=lambda s: s["priority"])
        services_names = [s["name"] for s in services_sorted]
        return services_names


class NabWebView(BaseView):
    def template_name(self):
        return "nabweb/index.html"

    def get_context(self):
        context = super().get_context()
        context["services"] = BaseView.get_services("home")
        return context

    def post(self, request, *args, **kwargs):
        if "locale" in request.POST:
            config = Config.load()
            config.locale = request.POST["locale"]
            config.save()
            self.notify_config_update("nabd", "locale")
            user_language = to_language(config.locale)
            translation.activate(user_language)
            request.LANGUAGE_CODE = translation.get_language()
        context = self.get_context()
        return render(request, self.template_name(), context=context)

    CONFIG_UPDATE_TIMEOUT_S = 2.0

    @classmethod
    def notify_config_update(cls, service, slot):
        """
        Tell nabd that a setting changed (nabd only answers for its locale).
        Nothing happens if nabd does not answer.
        """
        packet = {"type": "config-update", "service": service, "slot": slot}
        try:
            services.nabd_request(packet, cls.CONFIG_UPDATE_TIMEOUT_S)
        except services.NabdError:
            pass


class NabWebServicesView(BaseView):
    def template_name(self):
        return "nabweb/services/index.html"

    def get_context(self):
        context = super().get_context()
        context["services"] = BaseView.get_services("services")
        return context


class NabWebRfidView(BaseView):
    def template_name(self):
        return "nabweb/rfid/index.html"

    @staticmethod
    def get_rfid_services():
        services = []
        for config in apps.get_app_configs():
            if hasattr(config.module, "NABAZTAG_SERVICE_PRIORITY"):
                if hasattr(config.module, "NABAZTAG_RFID_APPLICATION_NAME"):
                    if config.module.NABAZTAG_RFID_APPLICATION_NAME:
                        app_name = config.module.NABAZTAG_RFID_APPLICATION_NAME
                        services.append({"app": config.name, "name": app_name})
        services_sorted = sorted(services, key=lambda s: s["name"])
        return services_sorted

    def get_context(self):
        context = super().get_context()
        gestalt = self.query_gestalt()
        if gestalt["status"] == "ok":
            rfid = {
                "status": "ok",
                "available": gestalt["result"]["hardware"]["rfid"],
            }
        else:
            rfid = gestalt
        context["rfid_support"] = rfid
        context["rfid_services"] = NabWebRfidView.get_rfid_services()
        return context


class NabWebRfidReadView(View):
    READ_TIMEOUT = 30.0
    MODE_TIMEOUT_S = 1.0
    # Red nose: a tag is expected.
    RED_NOSE = (
        "data:application/x-nabaztag-mtl-choreography;base64,"
        + base64.b64encode(bytes([0, 7, 4, 255, 0, 0, 0, 0])).decode()
    )

    @classmethod
    async def read_tag(cls, timeout):
        async with services.nabd_connection() as (reader, writer):
            await services.expect_idle(reader)
            # Interactive mode: every RFID event comes here, not to the
            # services.
            await services.exchange(
                reader,
                writer,
                {"type": "mode", "mode": "interactive", "events": ["rfid/*"]},
                cls.MODE_TIMEOUT_S,
            )
            services.send_packet(
                writer,
                {
                    "type": "command",
                    "sequence": [{"choreography": cls.RED_NOSE}],
                },
            )
            await writer.drain()
            try:
                return await asyncio.wait_for(cls.next_tag(reader), timeout)
            except asyncio.TimeoutError:
                return {
                    "status": "timeout",
                    "message": "No RFID tag was detected.",
                }

    @staticmethod
    async def next_tag(reader):
        while True:
            packet = await services.read_packet(reader)
            if (
                packet.get("type") == "rfid_event"
                and packet.get("event") != "removed"
            ):
                return {"status": "ok", "event": packet}

    def post(self, request, *args, **kwargs):
        try:
            result = asyncio.run(self.read_tag(self.READ_TIMEOUT))
        except services.NabdError as error:
            result = {"status": "error", "message": str(error)}
        return JsonResponse(result)


class NabWebRfidWriteView(View):
    WRITE_TIMEOUT = 30.0

    def post(self, request, *args, **kwargs):
        if (
            "tech" not in request.POST
            or "uid" not in request.POST
            or "picture" not in request.POST
            or "app" not in request.POST
        ):
            return JsonResponse(
                {"status": "error", "message": "Missing arguments."},
                status=400,
            )
        rfid = {
            "tech": request.POST["tech"],
            "uid": request.POST["uid"],
            "picture": request.POST["picture"],
            "app": request.POST["app"],
            "data": request.POST.get("data", ""),
        }
        try:
            picture = int(rfid["picture"])
        except ValueError:
            return services.error(400, "picture: a number")
        packet = {"type": "rfid_write", **rfid, "picture": picture}
        try:
            answer = services.nabd_request(
                packet, self.WRITE_TIMEOUT, idle=True
            )
        except services.NabdTimeout:
            return JsonResponse(
                {"status": "timeout", "message": "No RFID tag was detected."}
            )
        except services.NabdError as error:
            return JsonResponse({"status": "error", "message": str(error)})
        response = {"status": answer.get("status"), "rfid": rfid}
        if "message" in answer:
            response["message"] = answer["message"]
        return JsonResponse(response)


class NabWebSytemInfoView(BaseView):
    def template_name(self):
        return "nabweb/system-info/index.html"

    def get_os_info(self):
        version = "(Unknown)"
        if os.path.isdir("/boot/dietpi"):
            variant = "DietPi"
        elif os.path.isfile("/etc/rpi-issue"):
            variant = "Raspberry Pi"
        else:
            variant = ""
        try:
            with open("/etc/os-release") as release_f:
                line = release_f.readline()
                matchObj = re.match(r'PRETTY_NAME="(.+)"$', line, re.M)
                if matchObj:
                    version = matchObj.group(1)
        except FileNotFoundError:
            pass
        kernel_release = platform.release()
        kernel_build = platform.version()
        kernel_machine = platform.machine()
        matchObj = re.match(r"#[0-9]+", kernel_build)
        if matchObj:
            kernel_build = matchObj.group()
        version = (
            f"{version} - "
            f"Kernel {kernel_release} {kernel_build} {kernel_machine}"
        )
        hostname = os.popen("hostname").read().rstrip()
        ip_address = os.popen("hostname -I").read().rstrip()
        wifi_essid = os.popen("iwgetid -r").read().rstrip()
        try:
            with open("/proc/uptime", "r") as uptime_f:
                uptime = int(float(uptime_f.readline().split()[0]))
        except FileNotFoundError:
            uptime = 0
        ssh_state = os.popen("systemctl is-active dropbear").read().rstrip()
        if ssh_state == "inactive":
            ssh_state = os.popen("systemctl is-active ssh").read().rstrip()
        if ssh_state == "active" and os.path.isfile("/run/sshwarn"):
            ssh_state = "sshwarn"
        return {
            "variant": variant,
            "version": version,
            "hostname": hostname,
            "address": ip_address,
            "network": wifi_essid,
            "uptime": uptime,
            "ssh": ssh_state,
        }

    def get_pi_info(self):
        model = hardware.device_model()
        return {"model": model}

    def get_context(self):
        context = super().get_context()
        gestalt = self.query_gestalt()
        context["gestalt"] = gestalt
        context["os"] = self.get_os_info()
        context["pi"] = self.get_pi_info()
        return context


class NabWebHardwareTestView(View):
    TEST_TIMEOUT = 30.0
    TESTS = ("ears", "leds")  # tests of nabd

    def post(self, request, *args, **kwargs):
        test = kwargs.get("test")
        if test not in self.TESTS:
            return services.error(400, "test: ears or leds")
        try:
            result = services.nabd_request(
                {"type": "test", "test": test}, self.TEST_TIMEOUT
            )
        except services.NabdError as error:
            return JsonResponse({"status": "error", "message": str(error)})
        return JsonResponse({"status": "ok", "result": result})


class GitInfo:
    REPOSITORIES = {
        "pynab": ".",
        "sound_driver": "../wm8960",
        "ears_driver": "../tagtagtag-ears/",
        "rfid_driver": "../cr14/",
        "nfc_driver": "../st25r391x/",
        "nabblockly": "nabblockly",
        "pynab_cli": "../pynab_cli/",
    }
    NAMES = {
        "pynab": "Pynab",
        "sound_driver": "Tagtagtag sound card driver",
        "ears_driver": "Ears driver",
        "rfid_driver": "RFID reader driver",
        "nfc_driver": "NFC card driver",
        "nabblockly": "NabBlockly",
        "pynab_cli": "Pynab CLI",
    }

    # Unit read by upgrade.sh too (nabd.service is gone with nabd-rs).
    UNIT = "/lib/systemd/system/nabweb.service"

    @staticmethod
    def get_root_dir():
        """
        Installation directory: the WorkingDirectory of nabweb.service, or
        else the directory of this code.
        """
        try:
            with open(GitInfo.UNIT) as unit:
                for line in unit:
                    key, _, value = line.strip().partition("=")
                    if key == "WorkingDirectory" and value:
                        return value
        except OSError:
            pass
        return os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

    @staticmethod
    def get_repository_info(repository, cached=False, force=False):
        relpath = GitInfo.REPOSITORIES[repository]
        cache_key = f"git/info/{repository}"
        if not force:
            info = cache.get(cache_key)
            if info is not None:
                return info
        if cached:
            return None
        info = GitInfo.do_get_repository_info(repository, relpath)
        timeout = 600
        if info["status"] == "ok":
            timeout = 86400
        cache.set(cache_key, info, timeout)
        return info

    @staticmethod
    def git(repo_dir, *arguments):
        """Output of a git command, or "" if it fails."""
        return command_output(["git", "-C", repo_dir, *arguments])

    @staticmethod
    def do_get_repository_info(repository, relpath):
        # Normalized: the sudoers rules name the directories exactly.
        repo_dir = os.path.normpath(
            os.path.join(GitInfo.get_root_dir(), relpath)
        )
        try:
            repo_owner = pwd.getpwuid(os.stat(repo_dir).st_uid).pw_name
        except (FileNotFoundError, KeyError):
            return {
                "status": "error",
                "message": "Repository directory not found.",
                "info_date": datetime.datetime.now(),
                "name": GitInfo.NAMES[repository],
            }
        head_sha1 = GitInfo.git(repo_dir, "rev-parse", "HEAD")
        if head_sha1 == "":
            return {
                "status": "error",
                "message": "Cannot get HEAD - not a git repository?",
                "info_date": datetime.datetime.now(),
                "name": GitInfo.NAMES[repository],
            }
        info = {}
        info["head"] = head_sha1
        info["branch"] = GitInfo.git(
            repo_dir, "rev-parse", "--abbrev-ref", "HEAD"
        )
        # "" if on a purely local branch (and then the url too).
        upstream_branch = GitInfo.git(
            repo_dir, "rev-parse", "--abbrev-ref", "@{upstream}"
        )
        info["upstream_branch"] = upstream_branch
        remote = upstream_branch.split("/")[0]
        info["url"] = GitInfo.git(repo_dir, "remote", "get-url", remote)
        command_status(["git", "-C", repo_dir, "status", "-s"])
        info["local_changes"] = (
            command_status(
                ["git", "-C", repo_dir, "diff-index", "--quiet", "HEAD", "--"]
            )
            != 0
        )
        # The repository belongs to its owner: fetch as the owner
        # (nabweb/sudoers).
        fetched = (
            command_status(
                [
                    "sudo",
                    "-n",
                    "-u",
                    repo_owner,
                    "git",
                    "-C",
                    repo_dir,
                    "fetch",
                    "-t",
                    "-f",
                ]
            )
            == 0
        )
        commits_count = (
            GitInfo.git(
                repo_dir, "rev-list", "--count", f"HEAD..{upstream_branch}"
            )
            if fetched
            else ""
        )
        local_commits_count = GitInfo.git(
            repo_dir, "rev-list", "--count", f"{upstream_branch}..HEAD"
        )
        if commits_count == "":
            info["status"] = "error"
            info["message"] = (
                "Cannot get number of commits from upstream. "
                "Not connected to the internet?"
            )
        else:
            info["status"] = "ok"
            info["commits_count"] = int(commits_count)
            info["local_commits_count"] = int(local_commits_count)
        info["tag"] = GitInfo.git(
            repo_dir, "describe", "--long", "--tags", "--always"
        )
        info["info_date"] = datetime.datetime.now()
        info["name"] = GitInfo.NAMES[repository]
        return info


class NabWebUpgradeView(BaseView):
    def template_name(self):
        return "nabweb/upgrade/index.html"

    def get_context(self):
        context = super().get_context()
        last_check = None
        partial = False
        pynab_info = GitInfo.get_repository_info("pynab")
        for repository in GitInfo.REPOSITORIES.keys():
            info = GitInfo.get_repository_info(repository, cached=True)
            if info is None:
                partial = True
                continue
            context[repository] = info
            if last_check is None:
                last_check = info["info_date"]
            else:
                last_check = min(last_check, info["info_date"])
        updatable = (
            "commits_count" in pynab_info
            and pynab_info["commits_count"] > 0
            and "local_commits_count" in pynab_info
            and pynab_info["local_commits_count"] == 0
        )
        context["partial"] = partial
        context["updatable"] = updatable
        context["last_check"] = last_check
        return context


class NabWebUpgradeRepositoryInfoView(View):
    def get(self, request, *args, **kwargs):
        repository = kwargs.get("repository")
        repo_info = GitInfo.get_repository_info(repository)
        pynab_info = GitInfo.get_repository_info("pynab", cached=True)
        updatable = (
            pynab_info is not None
            and "commits_count" in pynab_info
            and pynab_info["commits_count"] > 0
            and "local_commits_count" in pynab_info
            and pynab_info["local_commits_count"] == 0
        )
        template_name = "nabweb/upgrade/_repository.html"
        context = {"repo": repo_info, "updatable": updatable}
        return render(request, template_name, context=context)


class NabWebUpgradeCheckNowView(View):
    def post(self, request, *args, **kwargs):
        for repository in GitInfo.REPOSITORIES.keys():
            GitInfo.get_repository_info(repository, force=True)
        return JsonResponse({"status": "ok"})


class NabWebUpgradeStatusView(View):
    def get(self, request, *args, **kwargs):
        repo_info = GitInfo.get_repository_info("pynab")
        return JsonResponse(repo_info)


class NabWebUpgradeNowView(View):
    """
    The upgrade runs in its own unit (nabweb/nabweb-upgrade.service, as the
    owner of the installation), out of nabweb: it survives the restart of
    nabweb at its end. upgrade.sh writes its current step in STEP_FILE.
    """

    UNIT = "nabweb-upgrade.service"
    STEP_FILE = "/tmp/pynab.upgrade"

    @classmethod
    def upgrading(cls):
        state = command_output(
            [
                "systemctl",
                "show",
                "--property=ActiveState",
                "--value",
                cls.UNIT,
            ]
        )
        return state in ("activating", "active", "deactivating")

    def get(self, request, *args, **kwargs):
        if not self.upgrading():
            return JsonResponse({"status": "done"})
        try:
            with open(self.STEP_FILE) as step_file:
                step = step_file.read().strip()
        except OSError:
            step = ""
        return JsonResponse({"status": "ok", "message": step})

    def post(self, request, *args, **kwargs):
        if self.upgrading():
            return JsonResponse({"status": "ok"})
        try:
            result = subprocess.run(
                [
                    "sudo",
                    "-n",
                    "/bin/systemctl",
                    "start",
                    "--no-block",
                    self.UNIT,
                ],
                capture_output=True,
                text=True,
                check=False,
                timeout=COMMAND_TIMEOUT_S,
            )
            message = result.stderr.strip()[-200:]
            started = result.returncode == 0
        except (OSError, subprocess.SubprocessError) as error:
            message, started = str(error), False
        if not started:
            return services.error(500, message)
        return services.ok()


class NabWebShutdownView(View):
    SHUTDOWN_TIMEOUT = 30.0
    MODES = ("shutdown", "reboot")  # modes of nabd

    @classmethod
    def os_shutdown(cls, mode):
        """Ask nabd to shut down or reboot the rabbit."""
        try:
            result = services.nabd_request(
                {"type": "shutdown", "mode": mode}, cls.SHUTDOWN_TIMEOUT
            )
        except services.NabdError as error:
            return {"status": "error", "message": str(error)}
        return {"status": "ok", "result": result}

    def post(self, request, *args, **kwargs):
        mode = kwargs.get("mode")
        if mode not in self.MODES:
            return services.error(400, "mode: shutdown or reboot")
        shutdown_result = self.os_shutdown(mode)
        return JsonResponse(shutdown_result)
