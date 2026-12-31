# The Unreal half of the mount clips in fights.mjs, run headless by the editor on Moore's RPG Template: getting on and
# off a horse and sitting it, each as a glTF of the mannequin moving.
import os

import unreal

OUT = os.environ['MOUNT_OUT']
HUMAN = '/Game/MRPGT/Animation/AnimationSequences/Human/'
CLIPS = ['Anim_Mount_Horse_A', 'Anim_Mount_Horse_B', 'Anim_Dismount_Horse_A', 'Anim_Mounted_On_Horse_A']

os.makedirs(OUT, exist_ok=True)
for name in CLIPS:
    clip = unreal.load_asset(HUMAN + name + '.' + name)
    ok = unreal.GLTFExporter.export_to_gltf(clip, os.path.join(OUT, name + '.glb'), unreal.GLTFExportOptions(), set())
    unreal.log('MOUNT %s %s %s' % (name, ok, clip.get_editor_property('sequence_length') if clip else None))
