.class public final enum Lfx/java/switches/Switches$Color;
.super Ljava/lang/Enum;
.source "Switches.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/switches/Switches;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Color"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/switches/Switches$Color;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/switches/Switches$Color;

.field public static final enum ALPHA:Lfx/java/switches/Switches$Color;

.field public static final enum BLUE:Lfx/java/switches/Switches$Color;

.field public static final enum GREEN:Lfx/java/switches/Switches$Color;

.field public static final enum RED:Lfx/java/switches/Switches$Color;


# direct methods
.method private static synthetic $values()[Lfx/java/switches/Switches$Color;
    .registers 4

    .line 6
    sget-object v0, Lfx/java/switches/Switches$Color;->RED:Lfx/java/switches/Switches$Color;

    sget-object v1, Lfx/java/switches/Switches$Color;->GREEN:Lfx/java/switches/Switches$Color;

    sget-object v2, Lfx/java/switches/Switches$Color;->BLUE:Lfx/java/switches/Switches$Color;

    sget-object v3, Lfx/java/switches/Switches$Color;->ALPHA:Lfx/java/switches/Switches$Color;

    filled-new-array {v0, v1, v2, v3}, [Lfx/java/switches/Switches$Color;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 7
    new-instance v0, Lfx/java/switches/Switches$Color;

    const-string v1, "RED"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/switches/Switches$Color;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/switches/Switches$Color;->RED:Lfx/java/switches/Switches$Color;

    new-instance v0, Lfx/java/switches/Switches$Color;

    const-string v1, "GREEN"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/java/switches/Switches$Color;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/switches/Switches$Color;->GREEN:Lfx/java/switches/Switches$Color;

    new-instance v0, Lfx/java/switches/Switches$Color;

    const-string v1, "BLUE"

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/java/switches/Switches$Color;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/switches/Switches$Color;->BLUE:Lfx/java/switches/Switches$Color;

    new-instance v0, Lfx/java/switches/Switches$Color;

    const-string v1, "ALPHA"

    const/4 v2, 0x3

    invoke-direct {v0, v1, v2}, Lfx/java/switches/Switches$Color;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/switches/Switches$Color;->ALPHA:Lfx/java/switches/Switches$Color;

    .line 6
    invoke-static {}, Lfx/java/switches/Switches$Color;->$values()[Lfx/java/switches/Switches$Color;

    move-result-object v0

    sput-object v0, Lfx/java/switches/Switches$Color;->$VALUES:[Lfx/java/switches/Switches$Color;

    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000
        }
        names = {
            "$enum$name",
            "$enum$ordinal"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()V"
        }
    .end annotation

    .line 6
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/switches/Switches$Color;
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

    .line 6
    const-class v0, Lfx/java/switches/Switches$Color;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/switches/Switches$Color;

    return-object v0
.end method

.method public static values()[Lfx/java/switches/Switches$Color;
    .registers 1

    .line 6
    sget-object v0, Lfx/java/switches/Switches$Color;->$VALUES:[Lfx/java/switches/Switches$Color;

    invoke-virtual {v0}, [Lfx/java/switches/Switches$Color;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/switches/Switches$Color;

    return-object v0
.end method
