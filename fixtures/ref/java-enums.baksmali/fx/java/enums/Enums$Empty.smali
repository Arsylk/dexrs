.class public final enum Lfx/java/enums/Enums$Empty;
.super Ljava/lang/Enum;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "Empty"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "Ljava/lang/Enum<",
        "Lfx/java/enums/Enums$Empty;",
        ">;"
    }
.end annotation


# static fields
.field private static final synthetic $VALUES:[Lfx/java/enums/Enums$Empty;


# direct methods
.method private static synthetic $values()[Lfx/java/enums/Enums$Empty;
    .registers 1

    .line 15
    const/4 v0, 0x0

    new-array v0, v0, [Lfx/java/enums/Enums$Empty;

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 1

    .line 15
    invoke-static {}, Lfx/java/enums/Enums$Empty;->$values()[Lfx/java/enums/Enums$Empty;

    move-result-object v0

    sput-object v0, Lfx/java/enums/Enums$Empty;->$VALUES:[Lfx/java/enums/Enums$Empty;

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

    .line 15
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V

    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lfx/java/enums/Enums$Empty;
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

    .line 15
    const-class v0, Lfx/java/enums/Enums$Empty;

    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;

    move-result-object v0

    check-cast v0, Lfx/java/enums/Enums$Empty;

    return-object v0
.end method

.method public static values()[Lfx/java/enums/Enums$Empty;
    .registers 1

    .line 15
    sget-object v0, Lfx/java/enums/Enums$Empty;->$VALUES:[Lfx/java/enums/Enums$Empty;

    invoke-virtual {v0}, [Lfx/java/enums/Enums$Empty;->clone()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, [Lfx/java/enums/Enums$Empty;

    return-object v0
.end method
