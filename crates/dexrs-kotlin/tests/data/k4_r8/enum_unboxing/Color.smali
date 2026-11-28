.class public final enum Lfx/r8test/Color;
.super Ljava/lang/Enum;

.field public static final enum RED:Lfx/r8test/Color;
.field public static final enum GREEN:Lfx/r8test/Color;
.field public static final enum BLUE:Lfx/r8test/Color;

.method static constructor <clinit>()V
    .registers 3
    new-instance v0, Lfx/r8test/Color;
    const-string v1, "RED"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lfx/r8test/Color;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lfx/r8test/Color;->RED:Lfx/r8test/Color;

    new-instance v0, Lfx/r8test/Color;
    const-string v1, "GREEN"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lfx/r8test/Color;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lfx/r8test/Color;->GREEN:Lfx/r8test/Color;

    new-instance v0, Lfx/r8test/Color;
    const-string v1, "BLUE"
    const/4 v2, 0x2
    invoke-direct {v0, v1, v2}, Lfx/r8test/Color;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lfx/r8test/Color;->BLUE:Lfx/r8test/Color;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

# Keep Enum.name() and Enum.ordinal() interned in DEX symbols
.method public final refSymbols()I
    .registers 2
    invoke-virtual {p0}, Ljava/lang/Enum;->name()Ljava/lang/String;
    invoke-virtual {p0}, Ljava/lang/Enum;->ordinal()I
    move-result v0
    return v0
.end method
