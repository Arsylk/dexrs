.class public final enum Lfx/java/enums/Enums$Mode;
.super Ljava/lang/Enum;
.source "Enums.java"

# interfaces
.implements Ljava/lang/Runnable;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Mode"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Mode;",
        ">;",
        "Ljava/lang/Runnable;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Mode;

.field static final DEFAULT:Lfx/java/enums/Enums$Mode;

.field public static final enum OFF:Lfx/java/enums/Enums$Mode;

.field public static final enum ON:Lfx/java/enums/Enums$Mode;


# instance fields
.field runs:I


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Mode;
    .registers 2

    .line 77
    sget-object v0, Lfx/java/enums/Enums$Mode;->ON:Lfx/java/enums/Enums$Mode;

    sget-object v1, Lfx/java/enums/Enums$Mode;->OFF:Lfx/java/enums/Enums$Mode;

    filled-new-array {v0, v1}, [Lfx/java/enums/Enums$Mode;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 3

    .line 78
    new-instance v0, Lfx/java/enums/Enums$Mode;

    const-string v1, "ON"

    const/4 v2, 0x0

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Mode;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Mode;->ON:Lfx/java/enums/Enums$Mode;

    new-instance v0, Lfx/java/enums/Enums$Mode;

    const-string v1, "OFF"

    const/4 v2, 0x1

    invoke-direct {v0, v1, v2}, Lfx/java/enums/Enums$Mode;-><init>(Ljava/lang/String;I)V

    sput-object v0, Lfx/java/enums/Enums$Mode;->OFF:Lfx/java/enums/Enums$Mode;

    .line 77
    invoke-static {}, Lfx/java/enums/Enums$Mode;->$values()[Lfx/java/enums/Enums$Mode;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Mode;->$VALUES:[Lfx/java/enums/Enums$Mode;

    .line 84
    sget-object v0, Lfx/java/enums/Enums$Mode;->OFF:Lfx/java/enums/Enums$Mode;

    sput-object v0, Lfx/java/enums/Enums$Mode;->DEFAULT:Lfx/java/enums/Enums$Mode;

    .line 85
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

    .line 77
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Mode;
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

    .line 77
    const-class v0, Lfx/java/enums/Enums$Mode;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Mode;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Mode;
    .registers 1

    .line 77
    sget-object v0, Lfx/java/enums/Enums$Mode;->$VALUES:[Lfx/java/enums/Enums$Mode;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Mode;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Mode;

    return-object v0
.end method


# virtual methods
.method public flip()Lfx/java/enums/Enums$Mode;
    .registers 2

    .line 93
    sget-object v0, Lfx/java/enums/Enums$Mode;->ON:Lfx/java/enums/Enums$Mode;

    if-ne p0, v0, :cond_0

    sget-object v0, Lfx/java/enums/Enums$Mode;->OFF:Lfx/java/enums/Enums$Mode;

    goto :goto_0

    :cond_0
    sget-object v0, Lfx/java/enums/Enums$Mode;->ON:Lfx/java/enums/Enums$Mode;

    :goto_0
    return-object v0
.end method

.method public run()V
    .registers 2

    .line 89
    iget v0, p0, Lfx/java/enums/Enums$Mode;->runs:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/enums/Enums$Mode;->runs:I

    .line 90
    return-void
.end method
