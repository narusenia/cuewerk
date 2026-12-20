// Editor picker for string fields marked [CuewerkName]: the names in the project of the scene's CuewerkAudio.
using System;
using System.Collections.Generic;
using System.IO;
using UnityEditor;
using UnityEngine;

namespace Cuewerk
{
    [CustomPropertyDrawer(typeof(CuewerkNameAttribute))]
    sealed class CuewerkNameDrawer : PropertyDrawer
    {
        const string None = "(none)";
        static string cachedPath;
        static DateTime cachedTime;
        static string[] cachedLines = Array.Empty<string>();

        public override void OnGUI(Rect position, SerializedProperty property, GUIContent label)
        {
            var a = (CuewerkNameAttribute)attribute;
            var names = property.propertyType == SerializedPropertyType.String ? Names(a.Kinds, Scope(property, a.Scope)) : null;
            if (names == null || names.Count == 0)
            {
                // No project to read (or a pack): plain text.
                EditorGUI.PropertyField(position, property, label);
                return;
            }
            var options = new List<string> { None };
            options.AddRange(names);
            string value = property.stringValue;
            int index = string.IsNullOrEmpty(value) ? 0 : options.IndexOf(value);
            if (index < 0)
            {
                options.Add(value + " (not in the project)");
                index = options.Count - 1;
            }
            EditorGUI.BeginProperty(position, label, property);
            int picked = EditorGUI.Popup(position, label.text, index, options.ToArray());
            if (picked != index) property.stringValue = picked == 0 ? "" : names[picked - 1];
            EditorGUI.EndProperty();
        }

        /// <summary>The cue a name belongs to: "" for project-level names, else the scope field's value.</summary>
        static string Scope(SerializedProperty property, string scope)
        {
            if (string.IsNullOrEmpty(scope)) return "";
            var parts = scope.Split('.');
            var p = property.serializedObject.FindProperty(parts[0]);
            if (parts.Length > 1)
            {
                var other = p?.objectReferenceValue;
                if (other == null) return null;
                p = new SerializedObject(other).FindProperty(parts[1]);
            }
            return p?.stringValue;
        }

        static List<string> Names(string[] kinds, string scope)
        {
            if (scope == null) return null;
            var audio = UnityEngine.Object.FindFirstObjectByType<CuewerkAudio>(FindObjectsInactive.Include);
            if (audio == null || string.IsNullOrEmpty(audio.projectFile)) return null;
            string path = CuewerkAudio.ResolveProject(audio.projectFile);
            if (!path.EndsWith(".kdl", StringComparison.OrdinalIgnoreCase) || !File.Exists(path)) return null;
            var time = File.GetLastWriteTimeUtc(path);
            if (path != cachedPath || time != cachedTime)
            {
                cachedPath = path;
                cachedTime = time;
                cachedLines = (CuewerkAudio.ProjectNames(path) ?? "").Split('\n');
            }
            var names = new List<string>();
            foreach (var line in cachedLines)
            {
                var f = line.Split('\t');
                if (f.Length == 3 && f[1] == scope && Array.IndexOf(kinds, f[0]) >= 0) names.Add(f[2]);
            }
            return names;
        }
    }
}
