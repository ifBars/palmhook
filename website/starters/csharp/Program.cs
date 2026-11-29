var natives = new Natives(new DemoBackend());
var entity = new EntityRef(1);
var character = new CharacterId(1);

var before = natives.GetPerscharOutfit(character);
natives.SetPerscharOutfit(character, new OutfitId(12));

Console.WriteLine($"Model: 0x{natives.GetEntityModel(entity):X}");
Console.WriteLine($"Outfit: {before.Value} -> {natives.GetPerscharOutfit(character).Value}");
