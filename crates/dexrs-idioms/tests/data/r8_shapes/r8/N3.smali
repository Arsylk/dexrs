.class public final enum Lr8/N3;
.super Ljava/lang/Enum;

# kotlinc 1.9+ enum, R8-renamed (mobywatel a2.n3, Compose material SheetValue): $values() is
# b(), $VALUES is d, $ENTRIES is e = EnumEntriesKt.enumEntries(d) (renamed r8/EE.a).

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lr8/N3;",
        ">;"
    }
.end annotation

.field public static final enum a:Lr8/N3;
.field public static final enum b:Lr8/N3;
.field public static final enum c:Lr8/N3;
.field private static final synthetic d:[Lr8/N3;
.field private static final synthetic e:Lr8/EL;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lr8/N3;
    const-string v1, "Hidden"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lr8/N3;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N3;->a:Lr8/N3;
    new-instance v0, Lr8/N3;
    const-string v1, "Expanded"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lr8/N3;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N3;->b:Lr8/N3;
    new-instance v0, Lr8/N3;
    const-string v1, "HalfExpanded"
    const/4 v2, 0x2
    invoke-direct {v0, v1, v2}, Lr8/N3;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N3;->c:Lr8/N3;
    invoke-static {}, Lr8/N3;->b()[Lr8/N3;
    move-result-object v0
    sput-object v0, Lr8/N3;->d:[Lr8/N3;
    invoke-static {v0}, Lr8/EE;->a([Ljava/lang/Enum;)Lr8/EL;
    move-result-object v0
    sput-object v0, Lr8/N3;->e:Lr8/EL;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private static final synthetic b()[Lr8/N3;
    .registers 3
    sget-object v0, Lr8/N3;->a:Lr8/N3;
    sget-object v1, Lr8/N3;->b:Lr8/N3;
    sget-object v2, Lr8/N3;->c:Lr8/N3;
    filled-new-array {v0, v1, v2}, [Lr8/N3;
    move-result-object v0
    return-object v0
.end method

.method public static valueOf(Ljava/lang/String;)Lr8/N3;
    .registers 2
    const-class v0, Lr8/N3;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object p0
    check-cast p0, Lr8/N3;
    return-object p0
.end method

.method public static values()[Lr8/N3;
    .registers 1
    sget-object v0, Lr8/N3;->d:[Lr8/N3;
    invoke-virtual {v0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/N3;
    return-object v0
.end method
