.class public final Lfx/java/java17/Patterns;
.super Ljava/lang/Object;
.source "Patterns.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/java17/Patterns$Node;,
        Lfx/java/java17/Patterns$Money;
    }
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 13
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static chain(I)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 138
    const-string v0, "end"

    const/4 v1, 0x0

    :goto_0
    and-int/lit8 v2, p0, 0x7

    if-ge v1, v2, :cond_0

    .line 139
    new-instance v2, Lfx/java/java17/Patterns$Node;

    invoke-direct {v2, v0, v1}, Lfx/java/java17/Patterns$Node;-><init>(Ljava/lang/Object;I)V

    add-int/lit8 v1, v1, 0x1

    move-object v0, v2

    goto :goto_0

    .line 141
    :cond_0
    invoke-static {v0}, Lfx/java/java17/Patterns;->depth(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public static charsOf(Ljava/lang/Object;)Ljava/lang/String;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 89
    instance-of v0, p0, Ljava/lang/CharSequence;

    if-eqz v0, :cond_0

    check-cast p0, Ljava/lang/CharSequence;

    .line 92
    invoke-interface {p0}, Ljava/lang/CharSequence;->length()I

    move-result p0

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "chars:"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0

    .line 90
    :cond_0
    const-string p0, "other"

    return-object p0
.end method

.method public static charsOfKind(ILjava/lang/String;)Ljava/lang/String;
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "s"
        }
    .end annotation

    .line 125
    invoke-static {p0, p1}, Lfx/java/java17/Patterns;->sample(ILjava/lang/String;)Ljava/lang/Object;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Patterns;->charsOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public static depth(Ljava/lang/Object;)I
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    const/4 v0, 0x0

    move v1, v0

    .line 112
    :goto_0
    instance-of v2, p0, Lfx/java/java17/Patterns$Node;

    if-eqz v2, :cond_0

    check-cast p0, Lfx/java/java17/Patterns$Node;

    add-int/lit8 v0, v0, 0x1

    .line 114
    iget v2, p0, Lfx/java/java17/Patterns$Node;->value:I

    add-int/2addr v1, v2

    .line 115
    iget-object p0, p0, Lfx/java/java17/Patterns$Node;->next:Ljava/lang/Object;

    goto :goto_0

    :cond_0
    mul-int/lit16 v0, v0, 0x3e8

    add-int/2addr v0, v1

    return v0
.end method

.method public static firstChar(Ljava/lang/Object;)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 102
    instance-of v0, p0, Ljava/lang/String;

    const/4 v1, 0x0

    if-eqz v0, :cond_1

    check-cast p0, Ljava/lang/String;

    invoke-virtual {p0}, Ljava/lang/String;->isEmpty()Z

    move-result v0

    if-eqz v0, :cond_0

    goto :goto_0

    .line 105
    :cond_0
    invoke-virtual {p0, v1}, Ljava/lang/String;->charAt(I)C

    move-result p0

    return p0

    :cond_1
    :goto_0
    return v1
.end method

.method public static firstCharOf(Ljava/lang/String;)I
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 133
    invoke-static {p0}, Lfx/java/java17/Patterns;->firstChar(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public static intValue(Ljava/lang/Object;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 97
    instance-of v0, p0, Ljava/lang/Number;

    if-eqz v0, :cond_0

    check-cast p0, Ljava/lang/Number;

    invoke-virtual {p0}, Ljava/lang/Number;->intValue()I

    move-result p0

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static intValueOfKind(I)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "kind"
        }
    .end annotation

    .line 129
    const-string v0, "n"

    invoke-static {p0, v0}, Lfx/java/java17/Patterns;->sample(ILjava/lang/String;)Ljava/lang/Object;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Patterns;->intValue(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public static lengthOf(Ljava/lang/Object;)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 72
    instance-of v0, p0, Ljava/lang/String;

    if-eqz v0, :cond_0

    check-cast p0, Ljava/lang/String;

    .line 73
    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result p0

    return p0

    .line 75
    :cond_0
    instance-of v0, p0, [I

    if-eqz v0, :cond_1

    check-cast p0, [I

    .line 76
    array-length p0, p0

    return p0

    .line 78
    :cond_1
    instance-of v0, p0, Ljava/lang/Integer;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Ljava/lang/Integer;

    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v1

    if-lez v1, :cond_2

    .line 79
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result p0

    return p0

    .line 81
    :cond_2
    instance-of v0, p0, Ljava/util/List;

    if-eqz v0, :cond_3

    check-cast p0, Ljava/util/List;

    .line 82
    invoke-interface {p0}, Ljava/util/List;->size()I

    move-result p0

    return p0

    :cond_3
    const/4 p0, -0x1

    return p0
.end method

.method public static lengthOfKind(ILjava/lang/String;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "s"
        }
    .end annotation

    .line 121
    invoke-static {p0, p1}, Lfx/java/java17/Patterns;->sample(ILjava/lang/String;)Ljava/lang/Object;

    move-result-object p0

    invoke-static {p0}, Lfx/java/java17/Patterns;->lengthOf(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public static moneyEquals(JJ)Z
    .registers 6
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

    .line 145
    new-instance v0, Lfx/java/java17/Patterns$Money;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Patterns$Money;-><init>(J)V

    new-instance v1, Lfx/java/java17/Patterns$Money;

    invoke-direct {v1, p2, p3}, Lfx/java/java17/Patterns$Money;-><init>(J)V

    invoke-virtual {v0, v1}, Lfx/java/java17/Patterns$Money;->equals(Ljava/lang/Object;)Z

    move-result p2

    if-eqz p2, :cond_0

    new-instance p2, Lfx/java/java17/Patterns$Money;

    invoke-direct {p2, p0, p1}, Lfx/java/java17/Patterns$Money;-><init>(J)V

    const-string p0, "x"

    invoke-virtual {p2, p0}, Lfx/java/java17/Patterns$Money;->equals(Ljava/lang/Object;)Z

    move-result p0

    if-nez p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public static sample(ILjava/lang/String;)Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "kind",
            "s"
        }
    .end annotation

    if-eqz p0, :cond_6

    const/4 v0, 0x1

    if-eq p0, v0, :cond_5

    const/4 v0, 0x2

    if-eq p0, v0, :cond_4

    const/4 v0, 0x3

    if-eq p0, v0, :cond_2

    const/4 v0, 0x4

    if-eq p0, v0, :cond_1

    const/4 p1, 0x5

    if-eq p0, p1, :cond_0

    const/4 p0, 0x0

    return-object p0

    :cond_0
    const-wide/high16 p0, 0x4004000000000000L    # 2.5

    .line 64
    invoke-static {p0, p1}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object p0

    return-object p0

    .line 58
    :cond_1
    new-instance p0, Ljava/util/ArrayList;

    invoke-direct {p0}, Ljava/util/ArrayList;-><init>()V

    .line 59
    invoke-interface {p0, p1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 60
    const-string p1, "x"

    invoke-interface {p0, p1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    return-object p0

    .line 56
    :cond_2
    new-instance p0, Ljava/lang/StringBuilder;

    if-nez p1, :cond_3

    const-string p1, "sb"

    :cond_3
    invoke-direct {p0, p1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    return-object p0

    :cond_4
    add-int/lit8 p1, p0, 0x1

    add-int/lit8 v0, p0, 0x2

    .line 54
    filled-new-array {p0, p1, v0}, [I

    move-result-object p0

    return-object p0

    :cond_5
    mul-int/lit8 p0, p0, 0x7

    .line 52
    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0

    :cond_6
    return-object p1
.end method
