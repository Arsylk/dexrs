.class public enum Lfx/kotlin/classes/Planet;
.super Ljava/lang/Enum;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/classes/Planet$EARTH;
    }
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/kotlin/classes/Planet;",
        ">;"
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u0018\n\u0002\u0018\u0002\n\u0002\u0010\u0010\n\u0000\n\u0002\u0010\u0006\n\u0002\u0008\t\n\u0002\u0010\u000e\n\u0000\u0008\u0086\u0081\u0002\u0018\u00002\u0008\u0012\u0004\u0012\u00020\u00000\u0001B\u0019\u0008\u0002\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0005\u0010\u0006J\u0008\u0010\u000c\u001a\u00020\rH\u0016J\u0006\u0010\u000e\u001a\u00020\u0003R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0007\u0010\u0008R\u0011\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\t\u0010\u0008j\u0002\u0008\nj\u0002\u0008\u000b"
    }
    d2 = {
        "Lfx/kotlin/classes/Planet;",
        "",
        "mass",
        "",
        "radius",
        "<init>",
        "(Ljava/lang/String;IDD)V",
        "getMass",
        "()D",
        "getRadius",
        "MERCURY",
        "EARTH",
        "label",
        "",
        "gravity"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field private static final synthetic $ENTRIES:Lkotlin/enums/EnumEntries;

.field private static final synthetic $VALUES:[Lfx/kotlin/classes/Planet;

.field public static final enum EARTH:Lfx/kotlin/classes/Planet;

.field public static final enum MERCURY:Lfx/kotlin/classes/Planet;


# instance fields
.field private final mass:D

.field private final radius:D


# direct methods
.method private static final synthetic $values()[Lfx/kotlin/classes/Planet;
    .registers 2

    sget-object v0, Lfx/kotlin/classes/Planet;->MERCURY:Lfx/kotlin/classes/Planet;

    sget-object v1, Lfx/kotlin/classes/Planet;->EARTH:Lfx/kotlin/classes/Planet;

    filled-new-array {v0, v1}, [Lfx/kotlin/classes/Planet;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 7

    .line 34
    new-instance v0, Lfx/kotlin/classes/Planet;

    const-wide v3, 0x44d17c665406e649L    # 3.303E23

    const-wide v5, 0x41429d0a00000000L    # 2439700.0

    const-string v1, "MERCURY"

    const/4 v2, 0x0

    invoke-direct/range {v0 .. v6}, Lfx/kotlin/classes/Planet;-><init>(Ljava/lang/String;IDD)V

    sput-object v0, Lfx/kotlin/classes/Planet;->MERCURY:Lfx/kotlin/classes/Planet;

    .line 35
    new-instance v0, Lfx/kotlin/classes/Planet$EARTH;

    const-string v1, "EARTH"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/kotlin/classes/Planet$EARTH;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/kotlin/classes/Planet;->EARTH:Lfx/kotlin/classes/Planet;

    invoke-static {}, Lfx/kotlin/classes/Planet;->$values()[Lfx/kotlin/classes/Planet;

    move-result-object v0

    sput-object v0, Lfx/kotlin/classes/Planet;->$VALUES:[Lfx/kotlin/classes/Planet;

    sget-object v0, Lfx/kotlin/classes/Planet;->$VALUES:[Lfx/kotlin/classes/Planet;

    check-cast v0, [Ljava/lang/Enum;

    invoke-static {v0}, Lkotlin/enums/EnumEntriesKt;->enumEntries([Ljava/lang/Enum;)Lkotlin/enums/EnumEntries;

    move-result-object v0

    sput-object v0, Lfx/kotlin/classes/Planet;->$ENTRIES:Lkotlin/enums/EnumEntries;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;IDD)V
    .registers 7
    .param p1, "$enum$name"    # Ljava/lang/String;
    .param p2, "$enum$ordinal"    # I
    .param p3, "mass"    # D
    .param p5, "radius"    # D
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(DD)V"
        }
    .end annotation

    .line 33
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    iput-wide p3, p0, Lfx/kotlin/classes/Planet;->mass:D

    iput-wide p5, p0, Lfx/kotlin/classes/Planet;->radius:D

    return-void
.end method

.method public synthetic constructor <init>(Ljava/lang/String;IDDLkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 8

    invoke-direct/range {p0 .. p6}, Lfx/kotlin/classes/Planet;-><init>(Ljava/lang/String;IDD)V

    return-void
.end method

.method public static getEntries()Lkotlin/enums/EnumEntries;
    .registers 1
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lkotlin/enums/EnumEntries<",
            "Lfx/kotlin/classes/Planet;",
            ">;"
        }
    .end annotation

    sget-object v0, Lfx/kotlin/classes/Planet;->$ENTRIES:Lkotlin/enums/EnumEntries;

    return-object v0
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/kotlin/classes/Planet;
    .registers 2

    const-class v0, Lfx/kotlin/classes/Planet;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/kotlin/classes/Planet;

    return-object v0
.end method

.method public static values()[Lfx/kotlin/classes/Planet;
    .registers 1

    sget-object v0, Lfx/kotlin/classes/Planet;->$VALUES:[Lfx/kotlin/classes/Planet;

    invoke-virtual {v0}, Ljava/lang/Object;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/kotlin/classes/Planet;

    return-object v0
.end method


# virtual methods
.method public final getMass()D
    .registers 3

    .line 33
    iget-wide v0, p0, Lfx/kotlin/classes/Planet;->mass:D

    return-wide v0
.end method

.method public final getRadius()D
    .registers 3

    .line 33
    iget-wide v0, p0, Lfx/kotlin/classes/Planet;->radius:D

    return-wide v0
.end method

.method public final gravity()D
    .registers 7

    .line 41
    const-wide v0, 0x3dd257b4d002790dL    # 6.673E-11

    iget-wide v2, p0, Lfx/kotlin/classes/Planet;->mass:D

    mul-double/2addr v2, v0

    iget-wide v0, p0, Lfx/kotlin/classes/Planet;->radius:D

    iget-wide v4, p0, Lfx/kotlin/classes/Planet;->radius:D

    mul-double/2addr v0, v4

    div-double/2addr v2, v0

    return-wide v2
.end method

.method public label()Ljava/lang/String;
    .registers 3

    .line 39
    invoke-virtual {p0}, Lfx/kotlin/classes/Planet;->name()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/util/Locale;->ROOT:Ljava/util/Locale;

    invoke-virtual {v0, v1}, Ljava/lang/String;->toLowerCase(Ljava/util/Locale;)Ljava/lang/String;

    move-result-object v0

    const-string v1, "toLowerCase(...)"

    invoke-static {v0, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullExpressionValue(Ljava/lang/Object;Ljava/lang/String;)V

    return-object v0
.end method
