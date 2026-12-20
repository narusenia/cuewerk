// GameObject > Cuewerk (and the Hierarchy's right-click Create menu): a GameObject with one cuewerk component.
using UnityEditor;
using UnityEngine;

namespace Cuewerk
{
    static class CuewerkMenu
    {
        // Below 50, so the items also show in the Hierarchy's right-click menu.
        const int Order = 20;

        [MenuItem("GameObject/Cuewerk/Cuewerk Audio", false, Order)]
        static void Audio(MenuCommand c) => Create<CuewerkAudio>("Cuewerk", c);

        [MenuItem("GameObject/Cuewerk/Cuewerk Cue", false, Order + 1)]
        static void Cue(MenuCommand c) => Create<CuewerkCue>("Cuewerk Cue", c);

        [MenuItem("GameObject/Cuewerk/Cuewerk Speaker", false, Order + 2)]
        static void Speaker(MenuCommand c) => Create<CuewerkSpeaker>("Cuewerk Speaker", c);

        [MenuItem("GameObject/Cuewerk/Cuewerk Listener", false, Order + 3)]
        static void Listener(MenuCommand c) => Create<CuewerkListener>("Cuewerk Listener", c);

        [MenuItem("GameObject/Cuewerk/Cuewerk Zone", false, Order + 4)]
        static void Zone(MenuCommand c) => Create<CuewerkZone>("Cuewerk Zone", c);

        static void Create<T>(string name, MenuCommand c) where T : Component
        {
            var go = new GameObject(name);
            var parent = c.context as GameObject;
            if (parent != null) GameObjectUtility.SetParentAndAlign(go, parent);
            else if (SceneView.lastActiveSceneView != null) go.transform.position = SceneView.lastActiveSceneView.pivot;
            go.AddComponent<T>();
            GameObjectUtility.EnsureUniqueNameForSibling(go);
            Undo.RegisterCreatedObjectUndo(go, "Create " + name);
            Selection.activeGameObject = go;
        }
    }
}
