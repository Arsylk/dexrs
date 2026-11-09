.class public final enum Lr8/FT2;
.super Ljava/lang/Enum;

# FT with the hoisted read of JT.e first used by the second constant: moved there, JT's
# initialiser would run after the first constant's construction (refused).

.field public static final enum A:Lr8/FT2;
.field public static final enum B:Lr8/FT2;
.field private static final synthetic c:[Lr8/FT2;
.field private final d:Lr8/JT;

.method static constructor <clinit>()V
    .registers 5
    new-instance v0, Lr8/FT2;
    sget-object v3, Lr8/JT;->e:Lr8/JT;
    const-string v1, "A"
    const/4 v2, 0x0
    const/4 v4, 0x0
    invoke-direct {v0, v1, v2, v4}, Lr8/FT2;-><init>(Ljava/lang/String;ILr8/JT;)V
    sput-object v0, Lr8/FT2;->A:Lr8/FT2;
    new-instance v1, Lr8/FT2;
    const-string v2, "B"
    const/4 v4, 0x1
    invoke-direct {v1, v2, v4, v3}, Lr8/FT2;-><init>(Ljava/lang/String;ILr8/JT;)V
    sput-object v1, Lr8/FT2;->B:Lr8/FT2;
    filled-new-array {v0, v1}, [Lr8/FT2;
    move-result-object v0
    sput-object v0, Lr8/FT2;->c:[Lr8/FT2;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;ILr8/JT;)V
    .registers 4
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/FT2;->d:Lr8/JT;
    return-void
.end method

.method public static values()[Lr8/FT2;
    .registers 1
    sget-object v0, Lr8/FT2;->c:[Lr8/FT2;
    invoke-virtual {v0}, [Lr8/FT2;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/FT2;
    return-object v0
.end method
