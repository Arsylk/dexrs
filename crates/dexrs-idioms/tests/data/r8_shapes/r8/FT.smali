.class public final enum Lr8/FT;
.super Ljava/lang/Enum;

# mobywatel androidx.datastore.preferences.protobuf.s1$b/u (protobuf FieldType): a static
# final field of another program class (JT's constant INT, `e`) read into a register before
# the first constant and reused by the second and by C, whose field R8 removed.

.field public static final enum A:Lr8/FT;
.field public static final enum B:Lr8/FT;
.field private static final synthetic c:[Lr8/FT;
.field private final d:Lr8/JT;

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lr8/FT;
    sget-object v3, Lr8/JT;->e:Lr8/JT;
    const-string v1, "A"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2, v3}, Lr8/FT;-><init>(Ljava/lang/String;ILr8/JT;)V
    sput-object v0, Lr8/FT;->A:Lr8/FT;
    new-instance v1, Lr8/FT;
    const-string v2, "B"
    const/4 v4, 0x1
    invoke-direct {v1, v2, v4, v3}, Lr8/FT;-><init>(Ljava/lang/String;ILr8/JT;)V
    sput-object v1, Lr8/FT;->B:Lr8/FT;
    new-instance v2, Lr8/FT;
    const-string v4, "C"
    const/4 v5, 0x2
    invoke-direct {v2, v4, v5, v3}, Lr8/FT;-><init>(Ljava/lang/String;ILr8/JT;)V
    filled-new-array {v0, v1, v2}, [Lr8/FT;
    move-result-object v0
    sput-object v0, Lr8/FT;->c:[Lr8/FT;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;ILr8/JT;)V
    .registers 4
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/FT;->d:Lr8/JT;
    return-void
.end method

.method public static values()[Lr8/FT;
    .registers 1
    sget-object v0, Lr8/FT;->c:[Lr8/FT;
    invoke-virtual {v0}, [Lr8/FT;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/FT;
    return-object v0
.end method
