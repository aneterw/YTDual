import os
import re
import shutil
import subprocess
import time
from youtube_transcript_api import YouTubeTranscriptApi

# ==================== Global Settings ====================
GLOBAL_PLAYER = ""  # "1"=PotPlayer, "2"=MPV, "3"=VLC；空白則執行時詢問
GLOBAL_YOUTUBE_URL = ""  # 貼上完整 YouTube 網址；空白則執行時詢問
# 目標語言（字幕下方翻譯的語言）；空白 = 不翻譯，只顯示來源語言單行字幕
# 請明確填入目標語言；已取消預設繁體中文
# 可用代碼：zh-TW 繁體中文、zh-CN 簡體中文、en 英文、ja 日文、ko 韓文、
#          es 西班牙文、fr 法文、de 德文、ru 俄文（亦可填中文名稱，如「繁體中文」）
# 來源語言與目標語言一致時不翻譯，不一致時才產生雙語字幕（上：來源／下：目標）
GLOBAL_TARGET_LANGUAGE = ""
# ====================================================

# 各目標語言對應的翻譯代碼（翻譯服務）
# 一律使用自有翻譯流程逐句翻譯，不採用 YouTube 原生或 YouTube 翻譯字幕
TARGET_LANGUAGES = {
    "zh-TW": {"name": "繁體中文",
              "service": {"google": "zh-TW", "caiyun": "zh-Hant", "youdao": "zh-CHT"}},
    "zh-CN": {"name": "简体中文",
              "service": {"google": "zh-CN", "caiyun": "zh-Hans", "youdao": "zh-CHS"}},
    "en":    {"name": "English",
              "service": {"google": "en", "caiyun": "en", "youdao": "en"}},
    "ja":    {"name": "日本語",
              "service": {"google": "ja", "caiyun": "ja", "youdao": "ja"}},
    "ko":    {"name": "한국어",
              "service": {"google": "ko", "caiyun": "ko", "youdao": "ko"}},
    "es":    {"name": "Español",
              "service": {"google": "es", "caiyun": "es", "youdao": "es"}},
    "fr":    {"name": "Français",
              "service": {"google": "fr", "caiyun": "fr", "youdao": "fr"}},
    "de":    {"name": "Deutsch",
              "service": {"google": "de", "caiyun": "de", "youdao": "de"}},
    "ru":    {"name": "Русский",
              "service": {"google": "ru", "caiyun": "ru", "youdao": "ru"}},
}

# ==================== 常用設定區 ====================
# 三款播放器執行檔路徑（若安裝在其他磁碟或資料夾，請自行修改路徑）
PLAYER_PATHS = {
    "1": ("PotPlayer", r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe"),
    "2": ("MPV", r"C:\Program Files\mpv\mpv.exe"),
    "3": ("VLC", r"C:\Program Files\VideoLAN\VLC\vlc.exe"),
}

# 預設播放器代號（直接按 Enter 時使用："1"=PotPlayer, "2"=MPV, "3"=VLC）
DEFAULT_PLAYER = "1"

# ====================================================

BASE_DIR = os.path.dirname(os.path.abspath(__file__))
CACHE_DIR = os.path.join(
    os.environ.get("APPDATA") or BASE_DIR, "YTDual", "subtitles"
)
os.makedirs(CACHE_DIR, exist_ok=True)
SRT_PATH = os.path.join(CACHE_DIR, "subtitle_dual.srt")


def format_time(seconds: float) -> str:
    ms = int(round(max(0.0, seconds) * 1000))
    h, ms = divmod(ms, 3600000)
    m, ms = divmod(ms, 60000)
    s, ms = divmod(ms, 1000)
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"


def clean_line(text: str) -> str:
    return re.sub(r"\s+", " ", text).strip()


def normalize_language(code: str) -> str:
    c = str(code).strip().lower().replace("_", "-")
    if c in ("zh-hant", "zh-tw", "zh-hk", "zh-mo"):
        return "zh-TW"
    if c in ("zh-hans", "zh-cn", "zh-sg"):
        return "zh-CN"
    return c.split("-")[0]


def resolve_target_language():
    raw = str(GLOBAL_TARGET_LANGUAGE).strip()
    if not raw:
        return None, None
    normalized = normalize_language(raw)
    for key, cfg in TARGET_LANGUAGES.items():
        if normalized == normalize_language(key) or raw.lower() == cfg["name"].lower():
            return key, cfg
    return raw, {
        "name": raw,
        "service": {"google": raw, "caiyun": raw, "youdao": raw},
    }


def translate_via_service(orig_data, translator, to_language, label):
    try:
        import translators as ts

        print(f"正在透過 {label} 翻譯字幕（目標：{to_language}）...")
        total = len(orig_data)
        translated = [""] * total
        batch_indices, batch_lines, char_count = [], [], 0
        batch_sent = 0

        def flush_batch(indices, lines):
            nonlocal batch_sent
            if not lines:
                return
            if batch_sent:
                time.sleep(0.4)
            batch_sent += 1
            res = str(ts.translate_text("\n".join(lines), translator=translator,
                                        to_language=to_language, timeout=10))
            line_map = {}
            for line in res.split("\n"):
                m = re.match(r"^[\[\【](\d+)[\]\】]\s*(.*)", line.strip())
                if m:
                    line_map[int(m.group(1))] = clean_line(m.group(2))
            for idx_num in indices:
                if idx_num in line_map:
                    translated[idx_num] = line_map[idx_num]

        for idx, item in enumerate(orig_data):
            tagged = f"[{idx}] {clean_line(item.text)}"
            if char_count + len(tagged) > 2000 and batch_lines:
                flush_batch(batch_indices, batch_lines)
                batch_indices, batch_lines, char_count = [], [], 0
            batch_indices.append(idx)
            batch_lines.append(tagged)
            char_count += len(tagged) + 1

        flush_batch(batch_indices, batch_lines)
        if sum(1 for text in translated if text) < total * 0.8:
            raise RuntimeError("翻譯結果不足，切換下一個服務")
        return translated, f"{label} 翻譯 ({to_language})"
    except Exception as e:
        print(f"{label} 翻譯異常：{e}")
        return None, str(e)


def translate_via_google(orig_data, target_cfg):
    services = (
        ("google", "Google"),
        ("caiyun", "彩雲"),
    )
    for translator, label in services:
        translated, info = translate_via_service(
            orig_data, translator, target_cfg["service"][translator], label
        )
        if translated is not None:
            return translated, info

    return None, "Google / 彩雲 翻譯皆失敗"


def get_target_language_list(orig_data, target_cfg):
    # 預估字幕大小（每條約 100 bytes）
    estimated_size = len(orig_data) * 100
    if estimated_size > 60000:  # 超過 60KB 直接跳過翻譯
        print(f"字幕內容過大（預計 {estimated_size} bytes），改用單行原文")
        return None, "字幕過大，跳過翻譯"
    # 小於 60KB 才嘗試翻譯（每批單次超時 10s，無整體超時）
    return translate_via_google(orig_data, target_cfg)


def generate_subtitle(url: str, source_language: str = "") -> bool:
    if os.path.exists(SRT_PATH):
        os.remove(SRT_PATH)

    m = re.search(r"(?:v=|youtu\.be/|shorts/)([a-zA-Z0-9_-]{11})", url)
    vid = m.group(1) if m else url.strip()

    ytt = YouTubeTranscriptApi()
    try:
        tlist = ytt.list(vid)
    except Exception:
        print("此影片不進行翻譯。")
        return False

    priority_langs = ["ja", "zh-Hant", "zh-TW", "zh-HK", "zh-Hans", "zh-CN", "en"]
    if source_language:
        code = source_language.strip()
        priority_langs = [code] + [
            lang for lang in priority_langs
            if normalize_language(lang) != normalize_language(code)
        ]
    try:
        tr = tlist.find_transcript(priority_langs)
    except Exception:
        tr = next(iter(tlist), None)

    if not tr:
        print("此影片不進行翻譯。")
        return False

    try:
        orig_data = tr.fetch()
    except Exception:
        print("此影片不進行翻譯。")
        return False

    source_language = tr.language

    target_key, target_cfg = resolve_target_language()
    no_target = target_cfg is None
    same_language = (not no_target) and normalize_language(tr.language_code) == normalize_language(target_key)

    trans_list, trans_source = (
        (None, "") if (no_target or same_language)
        else get_target_language_list(orig_data, target_cfg)
    )

    srt_lines = []
    total = len(orig_data)
    for i, item in enumerate(orig_data):
        start_sec = item.start
        raw_end_sec = item.start + item.duration

        if i + 1 < total:
            next_start = orig_data[i + 1].start
            end_sec = min(raw_end_sec, next_start) if next_start > start_sec else raw_end_sec
        else:
            end_sec = raw_end_sec

        start_str = format_time(start_sec)
        end_str = format_time(end_sec)
        orig_text = clean_line(item.text)

        if same_language or not trans_list:
            display_text = orig_text
        else:
            trans_text = clean_line(trans_list[i]) if i < len(trans_list) else ""
            if trans_text and trans_text != orig_text:
                display_text = f"{orig_text}\n{trans_text}"
            else:
                display_text = orig_text

        srt_lines.append(f"{i + 1}\n{start_str} --> {end_str}\n{display_text}\n")

    with open(SRT_PATH, "w", encoding="utf-8") as f:
        f.write("\n".join(srt_lines))

    if no_target:
        print(f"字幕模式：單行原文（{source_language}，未設定目標語言，不進行翻譯）")
    elif same_language:
        print(f"字幕模式：單行原文（{source_language}，來源與目標語言一致：{target_cfg['name']}）")
    elif trans_list:
        print(f"字幕模式：雙軌（上：{source_language} / 下：{trans_source}）")
    else:
        print(f"字幕模式：單行原文（{source_language}，因 {trans_source}）")

    return True


def resolve_player_exe(configured_path: str, exe_name: str) -> str:
    # 先檢查設定路徑，找不到則自動從系統環境變數 PATH 尋找
    if os.path.exists(configured_path):
        return configured_path
    found = shutil.which(exe_name)
    return found if found else ""


def get_vlc_stream_urls(url: str):
    """透過 yt-dlp 解析出 VLC 可直接播放的合併影音串流網址（確保有聲有影）"""
    if not shutil.which("yt-dlp"):
        return [url]
    try:
        print("正在透過 yt-dlp 解析 VLC 串流位址...")
        res = subprocess.run(
            ["yt-dlp", "-f", "bv+ba/b", "-g", url],
            capture_output=True,
            text=True,
            timeout=20,
        )
        streams = [line.strip() for line in res.stdout.splitlines() if line.strip()]
        if not streams:
            return [url]

        # VLC 對遠端 slave 網址會回 403；改下載體積很小的音訊檔當 slave
        match = re.search(r"(?:v=|youtu\.be/|shorts/)([a-zA-Z0-9_-]{11})", url)
        video_id = match.group(1) if match else re.sub(r"\W", "_", url)[:40]
        base = os.environ.get("APPDATA") or os.environ.get("TEMP") or "."
        audio_dir = os.path.join(base, "YTDual", "audio")
        os.makedirs(audio_dir, exist_ok=True)
        audio_path = os.path.join(audio_dir, f"{video_id}.m4a")
        if not os.path.exists(audio_path):
            print("正在下載 VLC 音訊...")
            audio_res = subprocess.run(
                ["yt-dlp", "-f", "ba[ext=m4a]/ba/b", "-o", audio_path, url],
                capture_output=True,
                text=True,
                timeout=120,
            )
            if audio_res.returncode != 0 or not os.path.exists(audio_path):
                print(f"音訊下載失敗：{audio_res.stderr[-300:]}")
                return [url]
        if len(streams) > 1:
            streams[1] = audio_path
        else:
            streams.append(audio_path)
        return streams
    except Exception as e:
        print(f"yt-dlp 解析失敗，改用原始網址啟動 VLC：{e}")
    return [url]


def launch_player(choice: str, url: str, has_sub: bool):
    name, cfg_path = PLAYER_PATHS[choice]
    exe_map = {"1": "PotPlayerMini64.exe", "2": "mpv.exe", "3": "vlc.exe"}
    exe_path = resolve_player_exe(cfg_path, exe_map[choice])

    if not exe_path:
        print(f"找不到 {name}！請確認是否已安裝，或修改程式頂部的 PLAYER_PATHS['{choice}'] 路徑。")
        return

    sub_exists = has_sub and os.path.exists(SRT_PATH)

    if choice == "1":  # PotPlayer
        cmd = [exe_path, url]
        if sub_exists:
            cmd.append(f"/sub={SRT_PATH}")

    elif choice == "2":  # MPV
        cmd = [exe_path, url]
        log_dir = os.path.join(os.environ.get("APPDATA", os.environ.get("TEMP", ".")), "YTDual")
        try:
            os.makedirs(log_dir, exist_ok=True)
            cmd.extend([f"--log-file={os.path.join(log_dir, 'mpv.log')}", "--msg-level=all=info"])
        except Exception:
            pass
        if sub_exists:
            cmd.append(f"--sub-file={SRT_PATH}")

    elif choice == "3":  # VLC
        stream_urls = get_vlc_stream_urls(url)
        cmd = [exe_path, stream_urls[0]]
        if len(stream_urls) > 1:
            cmd.append(f"--input-slave={stream_urls[1]}")
        cmd.append("--avcodec-hw=d3d11va")
        log_dir = os.path.join(os.environ.get("APPDATA", os.environ.get("TEMP", ".")), "YTDual")
        try:
            os.makedirs(log_dir, exist_ok=True)
            cmd.extend(["--file-logging", f"--logfile={os.path.join(log_dir, 'vlc.log')}", "--verbose=2"])
        except Exception:
            pass
        if sub_exists:
            cmd.append(f"--sub-file={SRT_PATH}")

    print(f"正在啟動 {name}...")
    subprocess.Popen(cmd)


def main():
    global GLOBAL_TARGET_LANGUAGE

    choice = str(GLOBAL_PLAYER).strip()
    if choice:
        print(f"使用 Global Settings 播放器代號：{choice}")
    else:
        print("請選擇播放器：")
        print("  1. PotPlayer")
        print("  2. MPV")
        print("  3. VLC")
        choice = input(f"請輸入代號 (1/2/3，直接按 Enter 預設為 {DEFAULT_PLAYER}): ").strip()
        if not choice:
            choice = DEFAULT_PLAYER
    if choice not in PLAYER_PATHS:
        print("無效的選項，已結束。")
        return

    url = str(GLOBAL_YOUTUBE_URL).strip()
    if not url:
        url = input("請貼上 YouTube 網址並按 Enter: ").strip()
        if not url:
            return

    target_raw = str(GLOBAL_TARGET_LANGUAGE).strip()
    if target_raw:
        print(f"使用 Global Settings 目標語言：{target_raw}")
    else:
        print("可用目標語言：zh-TW 繁體中文、zh-CN 简体中文、en 英文、ja 日文、ko 韓文、")
        print("             es 西班牙文、fr 法文、de 德文、ru 俄文")
        target_raw = input("請輸入目標語言（可直接填代碼或中文名稱；按 Enter 不翻譯）: ").strip()
        GLOBAL_TARGET_LANGUAGE = target_raw
        if target_raw:
            target_key, target_cfg = resolve_target_language()
            print(f"目標語言設定為：{target_cfg['name']} ({target_key})")
        else:
            print("未設定目標語言，將不進行翻譯，只顯示來源語言字幕。")

    has_sub = generate_subtitle(url)
    launch_player(choice, url, has_sub)


def cli_main():
    import argparse
    import json

    global GLOBAL_TARGET_LANGUAGE, SRT_PATH

    parser = argparse.ArgumentParser()
    parser.add_argument("--url", required=True)
    parser.add_argument("--target-language", default="")
    parser.add_argument("--source-language", default="")
    parser.add_argument("--srt-output", default="")
    parser.add_argument("--player", default="")
    parser.add_argument("--launch", action="store_true")
    args = parser.parse_args()

    GLOBAL_TARGET_LANGUAGE = args.target_language.strip()
    if args.srt_output:
        SRT_PATH = args.srt_output

    ok = generate_subtitle(args.url, args.source_language.strip())
    if args.launch and args.player in PLAYER_PATHS:
        launch_player(args.player, args.url, bool(ok))
    print("YTDUAL_RESULT " + json.dumps(
        {"ok": bool(ok), "srt": SRT_PATH, "player": args.player}, ensure_ascii=False
    ))


if __name__ == "__main__":
    import sys
    if "--url" in sys.argv:
        cli_main()
    else:
        main()
