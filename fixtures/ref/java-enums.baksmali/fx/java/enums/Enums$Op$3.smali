.class final enum Lfx/java/enums/Enums$Op$3;
.super Lfx/java/enums/Enums$Op;
.source "Enums.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/enums/Enums$Op;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4010
    name = null
.end annotation


# direct methods
.method private constructor <init>(Ljava/lang/String;ILjava/lang/String;)V
    .registers 5
    .param p3, "symbol"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x1000,
            0x1000,
            0x0
        }
        names = {
            "$enum$name",
            "$enum$ordinal",
            "symbol"
        }
    .end annotation

    .line 51
    const/4 v0, 0x0

    invoke-direct {p0, p1, p2, p3, v0}, Lfx/java/enums/Enums$Op;-><init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V

    return-void
.end method

.method synthetic constructor <init>(Ljava/lang/String;ILjava/lang/String;Lfx/java/enums/Enums-IA;)V
    .registers 5

    invoke-direct {p0, p1, p2, p3}, Lfx/java/enums/Enums$Op$3;-><init>(Ljava/lang/String;ILjava/lang/String;)V

    return-void
.end method


# virtual methods
.method public apply(II)I
    .registers 4
    .param p1, "a"    # I
    .param p2, "b"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 54
    sub-int v0, p1, p2

    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 2

    .line 59
    const-string v0, "minus"

    return-object v0
.end method
