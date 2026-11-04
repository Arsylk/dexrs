.class public final enum Lfx/java/enums/Enums$Planet;
.super Ljava/lang/Enum;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Planet"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Planet;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Planet;

.field public static final enum EARTH:Lfx/java/enums/Enums$Planet;

.field public static final enum MERCURY:Lfx/java/enums/Enums$Planet;

.field public static final enum VENUS:Lfx/java/enums/Enums$Planet;


# instance fields
.field private final mass:D

.field private final radius:D


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Planet;
    .registers 3

    .line 19
    sget-object v0, Lfx/java/enums/Enums$Planet;->MERCURY:Lfx/java/enums/Enums$Planet;

    sget-object v1, Lfx/java/enums/Enums$Planet;->VENUS:Lfx/java/enums/Enums$Planet;

    sget-object v2, Lfx/java/enums/Enums$Planet;->EARTH:Lfx/java/enums/Enums$Planet;

    filled-new-array {v0, v1, v2}, [Lfx/java/enums/Enums$Planet;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 9

    .line 20
    new-instance v0, Lfx/java/enums/Enums$Planet;

    const-wide v3, 0x44d17c665406e649L    # 3.303E23

    const-wide v5, 0x41429d0a00000000L    # 2439700.0

    const-string v1, "MERCURY"

    const/4 v2, 0x0

    invoke-direct/range {v0 .. v6}, Lfx/java/enums/Enums$Planet;-><init>(Ljava/lang/String;IDD)V

    sput-object v0, Lfx/java/enums/Enums$Planet;->MERCURY:Lfx/java/enums/Enums$Planet;

    .line 21
    new-instance v1, Lfx/java/enums/Enums$Planet;

    const-wide v4, 0x45101c341358518dL    # 4.869E24

    const-wide v6, 0x415715f600000000L    # 6051800.0

    const-string v2, "VENUS"

    const/4 v3, 0x1

    invoke-direct/range {v1 .. v7}, Lfx/java/enums/Enums$Planet;-><init>(Ljava/lang/String;IDD)V

    sput-object v1, Lfx/java/enums/Enums$Planet;->VENUS:Lfx/java/enums/Enums$Planet;

    .line 22
    new-instance v2, Lfx/java/enums/Enums$Planet;

    const-wide v5, 0x4513c5de6fc20c14L    # 5.976E24

    const-wide v7, 0x415854a700000000L    # 6378140.0

    const-string v3, "EARTH"

    const/4 v4, 0x2

    invoke-direct/range {v2 .. v8}, Lfx/java/enums/Enums$Planet;-><init>(Ljava/lang/String;IDD)V

    sput-object v2, Lfx/java/enums/Enums$Planet;->EARTH:Lfx/java/enums/Enums$Planet;

    .line 19
    invoke-static {}, Lfx/java/enums/Enums$Planet;->$values()[Lfx/java/enums/Enums$Planet;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Planet;->$VALUES:[Lfx/java/enums/Enums$Planet;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;IDD)V
    .registers 7
    .param p3, "mass"    # D
    .param p5, "radius"    # D
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000,
            0x0,
            0x0
        }
        names = {
            "$enum$name",
            "$enum$ordinal",
            "mass",
            "radius"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(DD)V"
        }
    .end annotation

    .line 27
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 28
    iput-wide p3, p0, Lfx/java/enums/Enums$Planet;->mass:D

    .line 29
    iput-wide p5, p0, Lfx/java/enums/Enums$Planet;->radius:D

    .line 30
    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Planet;
    .registers 2
    .param p0, "name"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000
        }
        names = {
            "name"
        }
    .end annotation

    .line 19
    const-class v0, Lfx/java/enums/Enums$Planet;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Planet;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Planet;
    .registers 1

    .line 19
    sget-object v0, Lfx/java/enums/Enums$Planet;->$VALUES:[Lfx/java/enums/Enums$Planet;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Planet;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Planet;

    return-object v0
.end method


# virtual methods
.method public surfaceGravity()D
    .registers 7

    .line 33
    const-wide v0, 0x3dd257b4d002790dL    # 6.673E-11

    iget-wide v2, p0, Lfx/java/enums/Enums$Planet;->mass:D

    mul-double/2addr v2, v0

    iget-wide v0, p0, Lfx/java/enums/Enums$Planet;->radius:D

    iget-wide v4, p0, Lfx/java/enums/Enums$Planet;->radius:D

    mul-double/2addr v0, v4

    div-double/2addr v2, v0

    return-wide v2
.end method
