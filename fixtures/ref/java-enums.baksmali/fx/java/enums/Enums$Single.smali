.class public final enum Lfx/java/enums/Enums$Single;
.super Ljava/lang/Enum;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Single"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Single;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Single;

.field public static final enum ONLY:Lfx/java/enums/Enums$Single;


# instance fields
.field public x:I


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Single;
    .registers 1

    .line 98
    sget-object v0, Lfx/java/enums/Enums$Single;->ONLY:Lfx/java/enums/Enums$Single;

    filled-new-array {v0}, [Lfx/java/enums/Enums$Single;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 99
    new-instance v0, Lfx/java/enums/Enums$Single;

    const-string v1, "ONLY"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Single;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Single;->ONLY:Lfx/java/enums/Enums$Single;

    .line 98
    invoke-static {}, Lfx/java/enums/Enums$Single;->$values()[Lfx/java/enums/Enums$Single;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Single;->$VALUES:[Lfx/java/enums/Enums$Single;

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

    .line 98
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    .line 104
    const/4 p1, 0x1

    iput p1, p0, Lfx/java/enums/Enums$Single;->x:I

    .line 98
    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Single;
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

    .line 98
    const-class v0, Lfx/java/enums/Enums$Single;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Single;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Single;
    .registers 1

    .line 98
    sget-object v0, Lfx/java/enums/Enums$Single;->$VALUES:[Lfx/java/enums/Enums$Single;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Single;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Single;

    return-object v0
.end method
