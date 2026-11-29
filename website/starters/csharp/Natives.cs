public readonly record struct EntityRef(ulong Token);
public readonly record struct CharacterId(uint Value);
public readonly record struct OutfitId(uint Value);

public interface INativeBackend
{
    uint GetEntityModel(EntityRef entity);
    OutfitId GetPerscharOutfit(CharacterId character);
    void SetPerscharOutfit(CharacterId character, OutfitId outfit);
}

public sealed class Natives(INativeBackend backend)
{
    public uint GetEntityModel(EntityRef entity) => backend.GetEntityModel(entity);
    public OutfitId GetPerscharOutfit(CharacterId character) => backend.GetPerscharOutfit(character);
    public void SetPerscharOutfit(CharacterId character, OutfitId outfit) =>
        backend.SetPerscharOutfit(character, outfit);
}

internal sealed class DemoBackend : INativeBackend
{
    private OutfitId _outfit = new(7);

    public uint GetEntityModel(EntityRef entity) => entity.Token == 1
        ? 0x1234u
        : throw new ArgumentException("The example backend only has entity 1.", nameof(entity));

    public OutfitId GetPerscharOutfit(CharacterId character)
    {
        RequireCharacter(character);
        return _outfit;
    }

    public void SetPerscharOutfit(CharacterId character, OutfitId outfit)
    {
        RequireCharacter(character);
        _outfit = outfit;
    }

    private static void RequireCharacter(CharacterId character)
    {
        if (character.Value != 1)
        {
            throw new ArgumentException("The example backend only has character 1.", nameof(character));
        }
    }
}
