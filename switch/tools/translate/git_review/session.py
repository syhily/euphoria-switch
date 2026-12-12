"""本机恢复点：按参考版本和路径隔离，按条目校验草稿。"""
import base64
import hashlib
import json
import os
from pathlib import Path
import tempfile

from .decisions import apply_decisions


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def checkpoint(root, base, paths):
    name = digest([base, sorted(paths)])[:24]
    return Path(root) / 'target/review/sessions' / f'{name}.json'


def load(path):
    return json.loads(path.read_text(encoding='utf-8')) if path.exists() else {}


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False, mode='w', encoding='utf-8') as f:
        json.dump(value, f, ensure_ascii=False, separators=(',', ':'))
    os.replace(f.name, path)


def original(saved, path, current):
    record = saved.get('files', {}).get(path)
    if record and record['digest'] == (hashlib.sha256(current).hexdigest() if current is not None else None):
        return base64.b64decode(record['bytes']) if record['bytes'] is not None else None
    return current


def restore(manifest, saved, public):
    saved_state = saved.get('state', {})
    state = {k: v for k, v in saved_state.items() if k not in ('reviewId', 'applied', 'revision', 'notes', 'accepted', 'approved', 'bookError')}
    signatures = {}
    applied = {}
    for scene in manifest['scenes']:
        sid = scene['id']
        for item in scene['changes']:
            key = item['key']
            signatures[key] = digest([item, scene['jp'].get(key)])[:24]
        if scene['path'] in saved.get('files', {}) and saved['files'][scene['path']]['digest'] == scene['digest']:
            applied[sid] = saved['files'][scene['path']]['choices']
    manifest['signatures'] = signatures
    manifest['appliedChoices'] = applied
    stale = {key for key, value in saved.get('signatures', {}).items() if signatures.get(key) != value}
    invalid = set()
    for sid, choices in list(state.get('choices', {}).items()):
        for key in list(choices):
            if key in stale or key not in signatures:
                invalid.add(key)
                del choices[key]
        if not choices:
            del state['choices'][sid]
    for name in ('flags', 'versions', 'checks'):
        for key in stale:
            state.get(name, {}).pop(key, None)
    for name in ('drafts', 'issueStates'):
        for key in list(state.get(name, {})):
            entry_key = key.rsplit(':', 1)[0] if not key.startswith('note:') else key[5:]
            if name == 'issueStates':
                entry_key = entry_key.split(':', 2)[-1]
            if entry_key in stale:
                invalid.add(entry_key)
                del state[name][key]
    if stale or saved_state.get('applied', {}) != applied:
        for stack in ('past', 'future'):
            state[stack] = [action for action in state.get(stack, []) if not action.get('disk')
                            and all(patch[1] not in stale and patch[0] in ('choices', 'checks', 'flags')
                                    for patch in action.get('changes', []))]
        affected = {key.split(':')[1] for key in stale if key.startswith('word:')}
        state['blockReviews'] = {k: v for k, v in state.get('blockReviews', {}).items() if k.split(':')[0] not in affected}
    state['applied'] = applied
    public['resume'] = state
    public['stale'] = sorted(invalid)
    public['preferences'] = saved.get('preferences', {})
    public['sessionRevision'] = manifest['sessionRevision'] = saved.get('revision', 0)


def store(manifest, state=None, preferences=None):
    path = Path(manifest['checkpoint'])
    saved = load(path)
    if saved.get('revision', 0) != manifest['sessionRevision']:
        raise ValueError('另一会话已更新工作进度，请重新生成页面')
    if state is not None:
        if not isinstance(state, dict) or not isinstance(preferences, dict):
            raise ValueError('进度格式无效')
        saved.update(state=state, preferences=preferences)
    files = {}
    for scene in manifest['scenes']:
        choices = manifest['appliedChoices'].get(scene['id'])
        if not choices:
            continue
        data = scene['originalBytes']
        files[scene['path']] = {'digest': scene['digest'], 'choices': choices,
                                'bytes': base64.b64encode(data).decode() if data is not None else None}
    saved.update(head=manifest['headCommit'], files=files, signatures=manifest['signatures'], revision=manifest['sessionRevision'] + 1)
    write(path, saved)
    manifest['sessionRevision'] = saved['revision']
    return saved['revision']


def apply_and_store(manifest, payload):
    previous = manifest["appliedChoices"]
    result = apply_decisions(manifest, payload)
    try:
        revision = store(manifest)
    except (OSError, ValueError):
        apply_decisions(manifest, {"reviewId": manifest["reviewId"], "choices": previous})
        raise
    if "revision" in payload:
        result["revision"] = revision
    return result
