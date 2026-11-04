.class public final enum Lfx/java/enums/Enums$Simple;
.super Ljava/lang/Enum;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Simple"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Simple;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Simple;

.field public static final enum A:Lfx/java/enums/Enums$Simple;

.field public static final enum B:Lfx/java/enums/Enums$Simple;

.field public static final enum C:Lfx/java/enums/Enums$Simple;


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Simple;
    .registers 3

    .line 10
    sget-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    sget-object v1, Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;

    sget-object v2, Lfx/java/enums/Enums$Simple;->C:Lfx/java/enums/Enums$Simple;

    filled-new-array {v0, v1, v2}, [Lfx/java/enums/Enums$Simple;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 11
    new-instance v0, Lfx/java/enums/Enums$Simple;

    const-string v1, "A"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Simple;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Simple;->A:Lfx/java/enums/Enums$Simple;

    new-instance v0, Lfx/java/enums/Enums$Simple;

    const-string v1, "B"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Simple;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Simple;->B:Lfx/java/enums/Enums$Simple;

    new-instance v0, Lfx/java/enums/Enums$Simple;

    const-string v1, "C"

    const/4 v2, 0x2

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Simple;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Simple;->C:Lfx/java/enums/Enums$Simple;

    .line 10
    invoke-static {}, Lfx/java/enums/Enums$Simple;->$values()[Lfx/java/enums/Enums$Simple;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Simple;->$VALUES:[Lfx/java/enums/Enums$Simple;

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

    .line 10
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Simple;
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

    .line 10
    const-class v0, Lfx/java/enums/Enums$Simple;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Simple;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Simple;
    .registers 1

    .line 10
    sget-object v0, Lfx/java/enums/Enums$Simple;->$VALUES:[Lfx/java/enums/Enums$Simple;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Simple;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Simple;

    return-object v0
.end method
