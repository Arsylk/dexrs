.class public final enum Lfx/java/java17/SwitchExpressions$Level;
.super Ljava/lang/Enum;
.source "SwitchExpressions.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/SwitchExpressions;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Level"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/java17/SwitchExpressions$Level;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/java17/SwitchExpressions$Level;

.field public static final enum HIGH:Lfx/java/java17/SwitchExpressions$Level;

.field public static final enum LOW:Lfx/java/java17/SwitchExpressions$Level;

.field public static final enum MID:Lfx/java/java17/SwitchExpressions$Level;


# direct methods
.method private static synthetic $values()[Lfx/java/java17/SwitchExpressions$Level;
    .registers 3

    .line 13
    sget-object v0, Lfx/java/java17/SwitchExpressions$Level;->LOW:Lfx/java/java17/SwitchExpressions$Level;

    sget-object v1, Lfx/java/java17/SwitchExpressions$Level;->MID:Lfx/java/java17/SwitchExpressions$Level;

    sget-object v2, Lfx/java/java17/SwitchExpressions$Level;->HIGH:Lfx/java/java17/SwitchExpressions$Level;

    filled-new-array {v0, v1, v2}, [Lfx/java/java17/SwitchExpressions$Level;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 14
    new-instance v0, Lfx/java/java17/SwitchExpressions$Level;

    const-string v1, "LOW"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/java17/SwitchExpressions$Level;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/java17/SwitchExpressions$Level;->LOW:Lfx/java/java17/SwitchExpressions$Level;

    new-instance v0, Lfx/java/java17/SwitchExpressions$Level;

    const-string v1, "MID"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/java/java17/SwitchExpressions$Level;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/java17/SwitchExpressions$Level;->MID:Lfx/java/java17/SwitchExpressions$Level;

    new-instance v0, Lfx/java/java17/SwitchExpressions$Level;

    const-string v1, "HIGH"

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/java/java17/SwitchExpressions$Level;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/java17/SwitchExpressions$Level;->HIGH:Lfx/java/java17/SwitchExpressions$Level;

    .line 13
    invoke-static {}, Lfx/java/java17/SwitchExpressions$Level;->$values()[Lfx/java/java17/SwitchExpressions$Level;

    move-result-object v0

    sput-object v0, Lfx/java/java17/SwitchExpressions$Level;->$VALUES:[Lfx/java/java17/SwitchExpressions$Level;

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

    .line 13
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/java17/SwitchExpressions$Level;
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

    .line 13
    const-class v0, Lfx/java/java17/SwitchExpressions$Level;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/java17/SwitchExpressions$Level;

    return-object v0
.end method

.method public static values()[Lfx/java/java17/SwitchExpressions$Level;
    .registers 1

    .line 13
    sget-object v0, Lfx/java/java17/SwitchExpressions$Level;->$VALUES:[Lfx/java/java17/SwitchExpressions$Level;

    invoke-virtual {v0}, [Lfx/java/java17/SwitchExpressions$Level;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/java17/SwitchExpressions$Level;

    return-object v0
.end method
