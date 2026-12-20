// Marks a string field as a name from the cuewerk project, for the editor's picker.
using UnityEngine;

namespace Cuewerk
{
    /// <summary>
    /// Shows a string field as a list of names from the project in <see cref="CuewerkAudio.projectFile"/>
    /// (free text still allowed). <c>Kinds</c> are names as in <c>cuewerk check</c>: cue, ambience, sound, bus,
    /// param, state, section, part, stinger, marker, layer. Names inside a cue need <c>Scope</c>: the field holding
    /// the cue's name, or <c>"other.field"</c> for a field of an object in field <c>other</c>.
    /// </summary>
    public sealed class CuewerkNameAttribute : PropertyAttribute
    {
        public readonly string[] Kinds;
        public string Scope;

        public CuewerkNameAttribute(params string[] kinds) => Kinds = kinds;
    }
}
