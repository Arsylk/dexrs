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

    .line 14
    return-void
.end method

.method public static chain(I)I
    .registers 4
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 137
    const-string v0, "end"

    .line 138
    .local v0, "o":Ljava/lang/Object;
    const/4 v1, 0x0

    .local v1, "i":I
    :goto_0
    and-int/lit8 v2, p0, 0x7

    if-ge v1, v2, :cond_0

    .line 139
    new-instance v2, Lfx/java/java17/Patterns$Node;

    invoke-direct {v2, v0, v1}, Lfx/java/java17/Patterns$Node;-><init>(Ljava/lang/Object;I)V

    move-object v0, v2

    .line 138
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 141
    .end local v1    # "i":I
    :cond_0
    invoke-static {v0}, Lfx/java/java17/Patterns;->depth(Ljava/lang/Object;)I

    move-result v1

    return v1
.end method

.method public static charsOf(Ljava/lang/Object;)Ljava/lang/String;
    .registers 5
    .param p0, "o"    # Ljava/lang/Object;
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

    move-object v0, p0

    check-cast v0, Ljava/lang/CharSequence;

    .line 92
    .local v0, "cs":Ljava/lang/CharSequence;
    invoke-interface {v0}, Ljava/lang/CharSequence;->length()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "chars:"

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    return-object v1

    .line 90
    .end local v0    # "cs":Ljava/lang/CharSequence;
    :cond_0
    const-string v0, "other"

    return-object v0
.end method

.method public static charsOfKind(ILjava/lang/String;)Ljava/lang/String;
    .registers 3
    .param p0, "kind"    # I
    .param p1, "s"    # Ljava/lang/String;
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

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Patterns;->charsOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static depth(Ljava/lang/Object;)I
    .registers 5
    .param p0, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 110
    const/4 v0, 0x0

    .line 111
    .local v0, "d":I
    const/4 v1, 0x0

    .line 112
    .local v1, "sum":I
    :goto_0
    instance-of v2, p0, Lfx/java/java17/Patterns$Node;

    if-eqz v2, :cond_0

    move-object v2, p0

    check-cast v2, Lfx/java/java17/Patterns$Node;

    .line 113
    .local v2, "n":Lfx/java/java17/Patterns$Node;
    add-int/lit8 v0, v0, 0x1

    .line 114
    iget v3, v2, Lfx/java/java17/Patterns$Node;->value:I

    add-int/2addr v1, v3

    .line 115
    iget-object p0, v2, Lfx/java/java17/Patterns$Node;->next:Ljava/lang/Object;

    goto :goto_0

    .line 117
    .end local v2    # "n":Lfx/java/java17/Patterns$Node;
    :cond_0
    mul-int/lit16 v2, v0, 0x3e8

    add-int/2addr v2, v1

    return v2
.end method

.method public static firstChar(Ljava/lang/Object;)I
    .registers 4
    .param p0, "o"    # Ljava/lang/Object;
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

    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    .local v0, "s":Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->isEmpty()Z

    move-result v2

    if-eqz v2, :cond_0

    goto :goto_0

    .line 105
    :cond_0
    invoke-virtual {v0, v1}, Ljava/lang/String;->charAt(I)C

    move-result v1

    return v1

    .line 103
    .end local v0    # "s":Ljava/lang/String;
    :cond_1
    :goto_0
    return v1
.end method

.method public static firstCharOf(Ljava/lang/String;)I
    .registers 2
    .param p0, "s"    # Ljava/lang/String;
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

    move-result v0

    return v0
.end method

.method public static intValue(Ljava/lang/Object;)I
    .registers 3
    .param p0, "o"    # Ljava/lang/Object;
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

    move-object v0, p0

    check-cast v0, Ljava/lang/Number;

    .local v0, "n":Ljava/lang/Number;
    invoke-virtual {v0}, Ljava/lang/Number;->intValue()I

    move-result v1

    goto :goto_0

    .end local v0    # "n":Ljava/lang/Number;
    :cond_0
    const/4 v1, 0x0

    :goto_0
    return v1
.end method

.method public static intValueOfKind(I)I
    .registers 2
    .param p0, "kind"    # I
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

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Patterns;->intValue(Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public static lengthOf(Ljava/lang/Object;)I
    .registers 3
    .param p0, "o"    # Ljava/lang/Object;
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

    move-object v0, p0

    check-cast v0, Ljava/lang/String;

    .line 73
    .local v0, "s":Ljava/lang/String;
    invoke-virtual {v0}, Ljava/lang/String;->length()I

    move-result v1

    return v1

    .line 75
    .end local v0    # "s":Ljava/lang/String;
    :cond_0
    instance-of v0, p0, [I

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, [I

    .line 76
    .local v0, "a":[I
    array-length v1, v0

    return v1

    .line 78
    .end local v0    # "a":[I
    :cond_1
    instance-of v0, p0, Ljava/lang/Integer;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Ljava/lang/Integer;

    .local v0, "i":Ljava/lang/Integer;
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v1

    if-lez v1, :cond_2

    .line 79
    invoke-virtual {v0}, Ljava/lang/Integer;->intValue()I

    move-result v1

    return v1

    .line 81
    .end local v0    # "i":Ljava/lang/Integer;
    :cond_2
    instance-of v0, p0, Ljava/util/List;

    if-eqz v0, :cond_3

    move-object v0, p0

    check-cast v0, Ljava/util/List;

    .line 82
    .local v0, "l":Ljava/util/List;, "Ljava/util/List<*>;"
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v1

    return v1

    .line 84
    .end local v0    # "l":Ljava/util/List;, "Ljava/util/List<*>;"
    :cond_3
    const/4 v0, -0x1

    return v0
.end method

.method public static lengthOfKind(ILjava/lang/String;)I
    .registers 3
    .param p0, "kind"    # I
    .param p1, "s"    # Ljava/lang/String;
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

    move-result-object v0

    invoke-static {v0}, Lfx/java/java17/Patterns;->lengthOf(Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public static moneyEquals(JJ)Z
    .registers 6
    .param p0, "a"    # J
    .param p2, "b"    # J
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

    move-result v0

    if-eqz v0, :cond_0

    new-instance v0, Lfx/java/java17/Patterns$Money;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Patterns$Money;-><init>(J)V

    const-string v1, "x"

    invoke-virtual {v0, v1}, Lfx/java/java17/Patterns$Money;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static sample(ILjava/lang/String;)Ljava/lang/Object;
    .registers 4
    .param p0, "kind"    # I
    .param p1, "s"    # Ljava/lang/String;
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

    .line 48
    packed-switch p0, :pswitch_data_0

    .line 66
    const/4 v0, 0x0

    return-object v0

    .line 64
    :pswitch_0
    const-wide/high16 v0, 0x4004000000000000L    # 2.5

    invoke-static {v0, v1}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v0

    return-object v0

    .line 58
    :pswitch_1
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 59
    .local v0, "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    invoke-interface {v0, p1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 60
    const-string v1, "x"

    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 61
    return-object v0

    .line 56
    .end local v0    # "list":Ljava/util/List;, "Ljava/util/List<Ljava/lang/String;>;"
    :pswitch_2
    new-instance v0, Ljava/lang/StringBuilder;

    if-nez p1, :cond_0

    const-string v1, "sb"

    goto :goto_0

    :cond_0
    move-object v1, p1

    :goto_0
    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    return-object v0

    .line 54
    :pswitch_3
    add-int/lit8 v0, p0, 0x1

    add-int/lit8 v1, p0, 0x2

    filled-new-array {p0, v0, v1}, [I

    move-result-object v0

    return-object v0

    .line 52
    :pswitch_4
    mul-int/lit8 v0, p0, 0x7

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0

    .line 50
    :pswitch_5
    return-object p1

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_5
        :pswitch_4
        :pswitch_3
        :pswitch_2
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method
