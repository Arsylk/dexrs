.class public final Lfx/kotlin/control/ControlKt;
.super Ljava/lang/Object;
.source "Control.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/control/ControlKt$WhenMappings;
    }
.end annotation

.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nControl.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Control.kt\nfx/kotlin/control/ControlKt\n+ 2 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n*L\n1#1,177:1\n2208#2,3:178\n*S KotlinDebug\n*F\n+ 1 Control.kt\nfx/kotlin/control/ControlKt\n*L\n97#1:178,3\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000R\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000b\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0003\n\u0002\u0010\u000c\n\u0002\u0008\u0004\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0000\n\u0002\u0008\u0005\n\u0002\u0010 \n\u0000\n\u0002\u0010\u0015\n\u0000\n\u0002\u0010$\n\u0002\u0008\u0003\n\u0002\u0010\u0011\n\u0002\u0008\t\n\u0002\u0010\u0002\u001a\u000e\u0010\u0000\u001a\u00020\u00012\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0004\u001a\u00020\u00052\u0006\u0010\u0006\u001a\u00020\u0007\u001a\u000e\u0010\u0008\u001a\u00020\u00032\u0006\u0010\t\u001a\u00020\u0001\u001a\u0016\u0010\n\u001a\u00020\u000b2\u0006\u0010\u000c\u001a\u00020\u00032\u0006\u0010\r\u001a\u00020\u0005\u001a\u000e\u0010\u000e\u001a\u00020\u00032\u0006\u0010\u000f\u001a\u00020\u0010\u001a\u0010\u0010\u0011\u001a\u00020\u00012\u0008\u0010\u0002\u001a\u0004\u0018\u00010\u0012\u001a\u000e\u0010\u0013\u001a\u00020\u00032\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010\u0014\u001a\u00020\u00032\u0006\u0010\u0015\u001a\u00020\u0003\u001a0\u0010\u0016\u001a\u00020\u00032\u000c\u0010\u0017\u001a\u0008\u0012\u0004\u0012\u00020\u00010\u00182\u0006\u0010\u0019\u001a\u00020\u001a2\u0012\u0010\u001b\u001a\u000e\u0012\u0004\u0012\u00020\u0001\u0012\u0004\u0012\u00020\u00030\u001c\u001a\u000e\u0010\u001d\u001a\u00020\u00032\u0006\u0010\u0015\u001a\u00020\u0003\u001a\u0019\u0010\u001e\u001a\u00020\u00032\u000c\u0010\u001f\u001a\u0008\u0012\u0004\u0012\u00020\u001a0 \u00a2\u0006\u0002\u0010!\u001a\u0016\u0010\"\u001a\u00020\u00032\u0006\u0010\u0017\u001a\u00020\u001a2\u0006\u0010#\u001a\u00020\u0003\u001a\u000e\u0010$\u001a\u00020\u00032\u0006\u0010\u0002\u001a\u00020\u0003\u001a\u000e\u0010%\u001a\u00020\u00032\u0006\u0010&\u001a\u00020\u0001\u001a\u0016\u0010\'\u001a\u00020\u00032\u000e\u0010\u0017\u001a\n\u0012\u0006\u0012\u0004\u0018\u00010\u00010\u0018\u001a\u0006\u0010(\u001a\u00020\u0001\u001a\u0006\u0010)\u001a\u00020*"
    }
    d2 = {
        "classify",
        "",
        "x",
        "",
        "isWeekend",
        "",
        "d",
        "Lfx/kotlin/control/Day;",
        "colour",
        "name",
        "grade",
        "",
        "score",
        "bonus",
        "eval",
        "e",
        "Lfx/kotlin/control/Expr;",
        "describe",
        "",
        "statement",
        "ranges",
        "n",
        "collections",
        "xs",
        "",
        "arr",
        "",
        "m",
        "",
        "whileLoops",
        "labeled",
        "grid",
        "",
        "([[I)I",
        "search",
        "target",
        "sign",
        "parse",
        "s",
        "firstLength",
        "useAll",
        "main",
        ""
    }
    k = 0x2
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method public static final classify(I)Ljava/lang/String;
    .registers 5
    .param p0, "x"    # I

    .line 13
    nop

    .line 14
    if-nez p0, :cond_0

    const-string v0, "zero"

    goto :goto_4

    .line 15
    :cond_0
    const/4 v0, 0x1

    if-eq p0, v0, :cond_8

    const/4 v1, 0x2

    if-eq p0, v1, :cond_8

    const/4 v1, 0x3

    if-ne p0, v1, :cond_1

    goto :goto_3

    .line 16
    :cond_1
    const/4 v1, 0x4

    const/16 v2, 0xa

    const/4 v3, 0x0

    if-gt v1, p0, :cond_2

    if-ge p0, v2, :cond_2

    move v1, v0

    goto :goto_0

    :cond_2
    move v1, v3

    :goto_0
    if-eqz v1, :cond_3

    const-string v0, "several"

    goto :goto_4

    .line 17
    :cond_3
    if-gt v2, p0, :cond_4

    const/16 v1, 0x64

    if-ge p0, v1, :cond_4

    move v1, v0

    goto :goto_1

    :cond_4
    move v1, v3

    :goto_1
    if-eqz v1, :cond_5

    const-string v0, "many"

    goto :goto_4

    .line 18
    :cond_5
    if-ltz p0, :cond_6

    const/16 v1, 0x3e9

    if-ge p0, v1, :cond_6

    goto :goto_2

    :cond_6
    move v0, v3

    :goto_2
    if-nez v0, :cond_7

    const-string v0, "out of range"

    goto :goto_4

    .line 19
    :cond_7
    const-string v0, "lots"

    goto :goto_4

    .line 15
    :cond_8
    :goto_3
    const-string v0, "few"

    .line 20
    :goto_4
    return-object v0
.end method

.method public static final collections(Ljava/util/List;[ILjava/util/Map;)I
    .registers 13
    .param p0, "xs"    # Ljava/util/List;
    .param p1, "arr"    # [I
    .param p2, "m"    # Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;[I",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    const-string v0, "xs"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "arr"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "m"

    invoke-static {p2, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 91
    const/4 v0, 0x0

    .line 92
    .local v0, "acc":I
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_0

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/String;

    .local v2, "x":Ljava/lang/String;
    invoke-virtual {v2}, Ljava/lang/String;->length()I

    move-result v3

    add-int/2addr v0, v3

    .end local v2    # "x":Ljava/lang/String;
    goto :goto_0

    .line 93
    :cond_0
    move-object v1, p0

    check-cast v1, Ljava/lang/Iterable;

    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v1

    const/4 v2, 0x0

    move v3, v2

    :goto_1
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v4

    if-eqz v4, :cond_1

    move v4, v3

    .local v4, "i":I
    add-int/lit8 v3, v3, 0x1

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Ljava/lang/String;

    .local v5, "x":Ljava/lang/String;
    invoke-virtual {v5}, Ljava/lang/String;->length()I

    move-result v6

    mul-int/2addr v6, v4

    add-int/2addr v0, v6

    goto :goto_1

    .line 94
    .end local v4    # "i":I
    .end local v5    # "x":Ljava/lang/String;
    :cond_1
    const/4 v1, 0x0

    .local v1, "i":I
    move-object v3, p0

    check-cast v3, Ljava/util/Collection;

    invoke-interface {v3}, Ljava/util/Collection;->size()I

    move-result v3

    :goto_2
    if-ge v1, v3, :cond_2

    add-int/2addr v0, v1

    add-int/lit8 v1, v1, 0x1

    goto :goto_2

    .line 95
    .end local v1    # "i":I
    :cond_2
    array-length v1, p1

    :goto_3
    if-ge v2, v1, :cond_3

    aget v3, p1, v2

    .local v3, "v":I
    add-int/2addr v0, v3

    .end local v3    # "v":I
    add-int/lit8 v2, v2, 0x1

    goto :goto_3

    .line 96
    :cond_3
    invoke-interface {p2}, Ljava/util/Map;->entrySet()Ljava/util/Set;

    move-result-object v1

    invoke-interface {v1}, Ljava/util/Set;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_4
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_4

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/util/Map$Entry;

    invoke-interface {v2}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/String;

    .local v3, "k":Ljava/lang/String;
    invoke-interface {v2}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Number;

    invoke-virtual {v2}, Ljava/lang/Number;->intValue()I

    move-result v2

    .local v2, "v":I
    invoke-virtual {v3}, Ljava/lang/String;->length()I

    move-result v4

    add-int/2addr v4, v2

    add-int/2addr v0, v4

    .end local v2    # "v":I
    .end local v3    # "k":Ljava/lang/String;
    goto :goto_4

    .line 97
    :cond_4
    move-object v1, p0

    check-cast v1, Ljava/lang/Iterable;

    .local v1, "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    const/4 v2, 0x0

    .line 178
    .local v2, "$i$f$forEachIndexed":I
    const/4 v3, 0x0

    .line 179
    .local v3, "index$iv":I
    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v4

    :goto_5
    invoke-interface {v4}, Ljava/util/Iterator;->hasNext()Z

    move-result v5

    if-eqz v5, :cond_6

    invoke-interface {v4}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    .local v5, "item$iv":Ljava/lang/Object;
    add-int/lit8 v6, v3, 0x1

    .end local v3    # "index$iv":I
    .local v6, "index$iv":I
    if-gez v3, :cond_5

    invoke-static {}, Lkotlin/collections/CollectionsKt;->throwIndexOverflow()V

    :cond_5
    move-object v7, v5

    check-cast v7, Ljava/lang/String;

    .local v3, "i":I
    .local v7, "s":Ljava/lang/String;
    const/4 v8, 0x0

    .line 97
    .local v8, "$i$a$-forEachIndexed-ControlKt$collections$1":I
    invoke-virtual {v7}, Ljava/lang/String;->length()I

    move-result v9

    add-int/2addr v9, v3

    add-int/2addr v0, v9

    .line 179
    .end local v3    # "i":I
    .end local v7    # "s":Ljava/lang/String;
    .end local v8    # "$i$a$-forEachIndexed-ControlKt$collections$1":I
    move v3, v6

    .end local v5    # "item$iv":Ljava/lang/Object;
    goto :goto_5

    .line 180
    .end local v6    # "index$iv":I
    .local v3, "index$iv":I
    :cond_6
    nop

    .line 98
    .end local v1    # "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    .end local v2    # "$i$f$forEachIndexed":I
    .end local v3    # "index$iv":I
    return v0
.end method

.method public static final colour(Ljava/lang/String;)I
    .registers 2
    .param p0, "name"    # Ljava/lang/String;

    const-string v0, "name"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 29
    invoke-virtual {p0}, Ljava/lang/String;->hashCode()I

    move-result v0

    sparse-switch v0, :sswitch_data_0

    :goto_0
    goto :goto_1

    :sswitch_0
    const-string v0, "green"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_0

    goto :goto_0

    .line 31
    :cond_0
    const v0, 0xff00

    goto :goto_2

    .line 29
    :sswitch_1
    const-string v0, "azure"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_1

    goto :goto_0

    :sswitch_2
    const-string v0, "blue"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_1

    goto :goto_0

    .line 32
    :cond_1
    const/16 v0, 0xff

    goto :goto_2

    .line 29
    :sswitch_3
    const-string v0, "red"

    invoke-virtual {p0, v0}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z

    move-result v0

    if-nez v0, :cond_2

    goto :goto_0

    .line 30
    :cond_2
    const/high16 v0, 0xff0000

    goto :goto_2

    .line 33
    :goto_1
    const/4 v0, 0x0

    .line 34
    :goto_2
    return v0

    nop

    :sswitch_data_0
    .sparse-switch
        0x1b891 -> :sswitch_3
        0x2e305a -> :sswitch_2
        0x590228f -> :sswitch_1
        0x5e0cf03 -> :sswitch_0
    .end sparse-switch
.end method

.method public static final describe(Ljava/lang/Object;)Ljava/lang/String;
    .registers 5
    .param p0, "x"    # Ljava/lang/Object;

    .line 53
    move-object v0, p0

    .line 54
    .local v0, "v":Ljava/lang/Object;
    if-nez v0, :cond_0

    const-string v1, "null"

    goto :goto_0

    .line 55
    :cond_0
    instance-of v1, v0, Ljava/lang/Integer;

    if-eqz v1, :cond_1

    move-object v1, v0

    check-cast v1, Ljava/lang/Number;

    invoke-virtual {v1}, Ljava/lang/Number;->intValue()I

    move-result v1

    add-int/lit8 v1, v1, 0x1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "int "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    goto :goto_0

    .line 56
    :cond_1
    instance-of v1, v0, Ljava/lang/String;

    if-eqz v1, :cond_2

    move-object v1, v0

    check-cast v1, Ljava/lang/String;

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "string "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    goto :goto_0

    .line 57
    :cond_2
    instance-of v1, v0, [I

    if-eqz v1, :cond_3

    move-object v1, v0

    check-cast v1, [I

    array-length v1, v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "ints "

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    goto :goto_0

    .line 58
    :cond_3
    const-string v1, "other"

    .line 59
    .end local v0    # "v":Ljava/lang/Object;
    :goto_0
    return-object v1
.end method

.method public static final eval(Lfx/kotlin/control/Expr;)I
    .registers 3
    .param p0, "e"    # Lfx/kotlin/control/Expr;

    const-string v0, "e"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 45
    nop

    .line 46
    instance-of v0, p0, Lfx/kotlin/control/Expr$Num;

    if-eqz v0, :cond_0

    move-object v0, p0

    check-cast v0, Lfx/kotlin/control/Expr$Num;

    invoke-virtual {v0}, Lfx/kotlin/control/Expr$Num;->getV()I

    move-result v0

    goto :goto_0

    .line 47
    :cond_0
    instance-of v0, p0, Lfx/kotlin/control/Expr$Add;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/kotlin/control/Expr$Add;

    invoke-virtual {v0}, Lfx/kotlin/control/Expr$Add;->getL()Lfx/kotlin/control/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v0

    move-object v1, p0

    check-cast v1, Lfx/kotlin/control/Expr$Add;

    invoke-virtual {v1}, Lfx/kotlin/control/Expr$Add;->getR()Lfx/kotlin/control/Expr;

    move-result-object v1

    invoke-static {v1}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v1

    add-int/2addr v0, v1

    goto :goto_0

    .line 48
    :cond_1
    instance-of v0, p0, Lfx/kotlin/control/Expr$Neg;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/control/Expr$Neg;

    invoke-virtual {v0}, Lfx/kotlin/control/Expr$Neg;->getE()Lfx/kotlin/control/Expr;

    move-result-object v0

    invoke-static {v0}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v0

    neg-int v0, v0

    goto :goto_0

    .line 49
    :cond_2
    sget-object v0, Lfx/kotlin/control/Expr$Zero;->INSTANCE:Lfx/kotlin/control/Expr$Zero;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_3

    const/4 v0, 0x0

    .line 50
    :goto_0
    return v0

    .line 45
    :cond_3
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method

.method public static final firstLength(Ljava/util/List;)I
    .registers 4
    .param p0, "xs"    # Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;)I"
        }
    .end annotation

    const-string v0, "xs"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 159
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v0

    :cond_0
    invoke-interface {v0}, Ljava/util/Iterator;->hasNext()Z

    move-result v1

    if-eqz v1, :cond_1

    invoke-interface {v0}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/String;

    .line 160
    .local v1, "x":Ljava/lang/String;
    if-eqz v1, :cond_0

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v2

    .line 161
    .local v2, "len":I
    if-lez v2, :cond_0

    return v2

    .line 163
    .end local v1    # "x":Ljava/lang/String;
    .end local v2    # "len":I
    :cond_1
    const/4 v0, 0x0

    return v0
.end method

.method public static final grade(IZ)C
    .registers 4
    .param p0, "score"    # I
    .param p1, "bonus"    # Z

    .line 37
    nop

    .line 38
    const/16 v0, 0x5a

    if-ge p0, v0, :cond_3

    if-eqz p1, :cond_0

    const/16 v0, 0x55

    if-lt p0, v0, :cond_0

    goto :goto_0

    .line 39
    :cond_0
    const/16 v0, 0x50

    if-lt p0, v0, :cond_1

    const/16 v0, 0x42

    goto :goto_1

    .line 40
    :cond_1
    if-ltz p0, :cond_2

    .line 41
    const/16 v0, 0x43

    goto :goto_1

    .line 40
    :cond_2
    new-instance v0, Ljava/lang/IllegalArgumentException;

    const-string v1, "negative"

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0

    .line 38
    :cond_3
    :goto_0
    const/16 v0, 0x41

    .line 42
    :goto_1
    return v0
.end method

.method public static final isWeekend(Lfx/kotlin/control/Day;)Z
    .registers 3
    .param p0, "d"    # Lfx/kotlin/control/Day;

    const-string v0, "d"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 23
    sget-object v0, Lfx/kotlin/control/ControlKt$WhenMappings;->$EnumSwitchMapping$0:[I

    invoke-virtual {p0}, Lfx/kotlin/control/Day;->ordinal()I

    move-result v1

    aget v0, v0, v1

    packed-switch v0, :pswitch_data_0

    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0

    .line 25
    :pswitch_0
    const/4 v0, 0x0

    goto :goto_0

    .line 24
    :pswitch_1
    const/4 v0, 0x1

    .line 26
    :goto_0
    return v0

    :pswitch_data_0
    .packed-switch 0x1
        :pswitch_1
        :pswitch_1
        :pswitch_0
        :pswitch_0
        :pswitch_0
        :pswitch_0
        :pswitch_0
    .end packed-switch
.end method

.method public static final labeled([[I)I
    .registers 7
    .param p0, "grid"    # [[I

    const-string v0, "grid"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 118
    const/4 v0, -0x1

    .line 119
    .local v0, "found":I
    const/4 v1, 0x0

    .local v1, "i":I
    move-object v2, p0

    check-cast v2, [Ljava/lang/Object;

    array-length v2, v2

    :goto_0
    if-ge v1, v2, :cond_2

    .line 120
    const/4 v3, 0x0

    .local v3, "j":I
    aget-object v4, p0, v1

    array-length v4, v4

    :goto_1
    if-ge v3, v4, :cond_1

    .line 121
    aget-object v5, p0, v1

    aget v5, v5, v3

    if-ltz v5, :cond_1

    .line 122
    aget-object v5, p0, v1

    aget v5, v5, v3

    if-nez v5, :cond_0

    .line 123
    mul-int/lit8 v2, v1, 0xa

    add-int v0, v2, v3

    .line 124
    goto :goto_2

    .line 120
    :cond_0
    add-int/lit8 v3, v3, 0x1

    goto :goto_1

    .line 119
    .end local v3    # "j":I
    :cond_1
    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 128
    .end local v1    # "i":I
    :cond_2
    :goto_2
    return v0
.end method

.method public static final main()V
    .registers 2

    .line 175
    invoke-static {}, Lfx/kotlin/control/ControlKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 176
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/control/ControlKt;->main()V

    return-void
.end method

.method public static final parse(Ljava/lang/String;)I
    .registers 4
    .param p0, "s"    # Ljava/lang/String;

    const-string v0, "parsed"

    const-string v1, "s"

    invoke-static {p0, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 149
    nop

    .line 150
    :try_start_0
    invoke-static {p0}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v1
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 154
    sget-object v2, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v2, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 155
    goto :goto_0

    .line 154
    :catchall_0
    move-exception v1

    sget-object v2, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v2, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    throw v1

    .line 151
    :catch_0
    move-exception v1

    .line 152
    .local v1, "e":Ljava/lang/NumberFormatException;
    nop

    .line 154
    .end local v1    # "e":Ljava/lang/NumberFormatException;
    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 155
    const/4 v1, -0x1

    :goto_0
    return v1
.end method

.method public static final ranges(I)I
    .registers 5
    .param p0, "n"    # I

    .line 79
    const/4 v0, 0x0

    .line 80
    .local v0, "acc":I
    const/4 v1, 0x1

    .local v1, "i":I
    if-gt v1, p0, :cond_0

    :goto_0
    add-int/2addr v0, v1

    if-eq v1, p0, :cond_0

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    .line 81
    .end local v1    # "i":I
    :cond_0
    move v1, p0

    .restart local v1    # "i":I
    const/4 v2, 0x1

    const/4 v3, -0x2

    invoke-static {p0, v2, v3}, Lkotlin/internal/ProgressionUtilKt;->getProgressionLastElement(III)I

    move-result v3

    if-gt v3, v1, :cond_1

    :goto_1
    sub-int/2addr v0, v1

    if-eq v1, v3, :cond_1

    add-int/lit8 v1, v1, -0x2

    goto :goto_1

    .line 82
    .end local v1    # "i":I
    :cond_1
    const/4 v1, 0x0

    .restart local v1    # "i":I
    :goto_2
    if-ge v1, p0, :cond_2

    mul-int/lit8 v3, v1, 0x2

    add-int/2addr v0, v3

    add-int/lit8 v1, v1, 0x1

    goto :goto_2

    .line 83
    .end local v1    # "i":I
    :cond_2
    if-gt v2, p0, :cond_4

    move v1, p0

    :cond_3
    move v3, v1

    .local v3, "i":I
    add-int/lit8 v1, v1, -0x1

    add-int/2addr v0, v3

    if-le v2, v1, :cond_3

    .line 84
    .end local v3    # "i":I
    :cond_4
    const/16 v1, 0x61

    .local v1, "c":C
    :goto_3
    const/16 v2, 0x66

    if-ge v1, v2, :cond_5

    add-int/2addr v0, v1

    add-int/lit8 v2, v1, 0x1

    int-to-char v1, v2

    goto :goto_3

    .line 85
    .end local v1    # "c":C
    :cond_5
    const/4 v1, 0x1

    .local v1, "i":I
    :goto_4
    if-ge v1, p0, :cond_6

    sub-int/2addr v0, v1

    add-int/lit8 v1, v1, 0x1

    goto :goto_4

    .line 86
    .end local v1    # "i":I
    :cond_6
    return v0
.end method

.method public static final search([II)I
    .registers 5
    .param p0, "xs"    # [I
    .param p1, "target"    # I

    const-string v0, "xs"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 133
    const/4 v0, 0x0

    .line 134
    .local v0, "i":I
    :goto_0
    nop

    .line 135
    array-length v1, p0

    const/4 v2, -0x1

    if-lt v0, v1, :cond_0

    return v2

    .line 136
    :cond_0
    aget v1, p0, v0

    .line 137
    if-ne v1, p1, :cond_1

    return v0

    .line 138
    :cond_1
    if-eq v1, v2, :cond_2

    .line 140
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 142
    :cond_2
    const/4 v1, -0x2

    return v1
.end method

.method public static final sign(I)I
    .registers 2
    .param p0, "x"    # I

    .line 146
    if-lez p0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    if-gez p0, :cond_1

    const/4 v0, -0x1

    goto :goto_0

    :cond_1
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static final statement(I)I
    .registers 3
    .param p0, "x"    # I

    .line 63
    const/4 v0, 0x0

    .line 64
    .local v0, "r":I
    rem-int/lit8 v1, p0, 0x3

    packed-switch v1, :pswitch_data_0

    .line 71
    add-int/lit8 v0, v0, -0x1

    goto :goto_0

    .line 69
    :pswitch_0
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 66
    :pswitch_1
    add-int/lit8 v0, v0, 0xa

    .line 67
    mul-int/lit8 v0, v0, 0x2

    .line 74
    :goto_0
    return v0

    nop

    :pswitch_data_0
    .packed-switch 0x0
        :pswitch_1
        :pswitch_0
    .end packed-switch
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 17

    .line 167
    new-instance v0, Lfx/kotlin/control/Expr$Add;

    new-instance v1, Lfx/kotlin/control/Expr$Num;

    const/4 v2, 0x1

    invoke-direct {v1, v2}, Lfx/kotlin/control/Expr$Num;-><init>(I)V

    check-cast v1, Lfx/kotlin/control/Expr;

    new-instance v3, Lfx/kotlin/control/Expr$Neg;

    sget-object v4, Lfx/kotlin/control/Expr$Zero;->INSTANCE:Lfx/kotlin/control/Expr$Zero;

    check-cast v4, Lfx/kotlin/control/Expr;

    invoke-direct {v3, v4}, Lfx/kotlin/control/Expr$Neg;-><init>(Lfx/kotlin/control/Expr;)V

    check-cast v3, Lfx/kotlin/control/Expr;

    invoke-direct {v0, v1, v3}, Lfx/kotlin/control/Expr$Add;-><init>(Lfx/kotlin/control/Expr;Lfx/kotlin/control/Expr;)V

    .line 168
    .local v0, "e":Lfx/kotlin/control/Expr$Add;
    const/4 v1, 0x5

    invoke-static {v1}, Lfx/kotlin/control/ControlKt;->classify(I)Ljava/lang/String;

    move-result-object v3

    sget-object v4, Lfx/kotlin/control/Day;->SAT:Lfx/kotlin/control/Day;

    invoke-static {v4}, Lfx/kotlin/control/ControlKt;->isWeekend(Lfx/kotlin/control/Day;)Z

    move-result v4

    const-string v5, "blue"

    invoke-static {v5}, Lfx/kotlin/control/ControlKt;->colour(Ljava/lang/String;)I

    move-result v5

    const/16 v6, 0x5b

    const/4 v7, 0x0

    invoke-static {v6, v7}, Lfx/kotlin/control/ControlKt;->grade(IZ)C

    move-result v6

    move-object v8, v0

    check-cast v8, Lfx/kotlin/control/Expr;

    invoke-static {v8}, Lfx/kotlin/control/ControlKt;->eval(Lfx/kotlin/control/Expr;)I

    move-result v8

    filled-new-array {v2}, [I

    move-result-object v9

    invoke-static {v9}, Lfx/kotlin/control/ControlKt;->describe(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v9

    .line 169
    const/4 v10, 0x3

    invoke-static {v10}, Lfx/kotlin/control/ControlKt;->statement(I)I

    move-result v11

    invoke-static {v1}, Lfx/kotlin/control/ControlKt;->ranges(I)I

    move-result v12

    const-string v13, "a"

    invoke-static {v13}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v13

    filled-new-array {v2}, [I

    move-result-object v14

    const-string v15, "k"

    move/from16 v16, v10

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v10

    invoke-static {v15, v10}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v10

    invoke-static {v10}, Lkotlin/collections/MapsKt;->mapOf(Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v10

    invoke-static {v13, v14, v10}, Lfx/kotlin/control/ControlKt;->collections(Ljava/util/List;[ILjava/util/Map;)I

    move-result v10

    invoke-static/range {v16 .. v16}, Lfx/kotlin/control/ControlKt;->whileLoops(I)I

    move-result v13

    .line 170
    filled-new-array {v2, v7}, [I

    move-result-object v2

    filled-new-array {v2}, [[I

    move-result-object v2

    invoke-static {v2}, Lfx/kotlin/control/ControlKt;->labeled([[I)I

    move-result v2

    const/4 v7, 0x6

    filled-new-array {v1, v7}, [I

    move-result-object v1

    invoke-static {v1, v7}, Lfx/kotlin/control/ControlKt;->search([II)I

    move-result v1

    const/4 v7, -0x3

    invoke-static {v7}, Lfx/kotlin/control/ControlKt;->sign(I)I

    move-result v7

    const-string v14, "x"

    invoke-static {v14}, Lfx/kotlin/control/ControlKt;->parse(Ljava/lang/String;)I

    move-result v14

    .line 171
    const/4 v15, 0x0

    move-object/from16 v16, v0

    .end local v0    # "e":Lfx/kotlin/control/Expr$Add;
    .local v16, "e":Lfx/kotlin/control/Expr$Add;
    const-string v0, "ab"

    filled-new-array {v15, v0}, [Ljava/lang/String;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    invoke-static {v0}, Lfx/kotlin/control/ControlKt;->firstLength(Ljava/util/List;)I

    move-result v0

    new-instance v15, Ljava/lang/StringBuilder;

    invoke-direct {v15}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v15, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v6}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v9}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v12}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v3

    invoke-virtual {v3, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v14}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 168
    return-object v0
.end method

.method public static final whileLoops(I)I
    .registers 3
    .param p0, "n"    # I

    .line 103
    const/4 v0, 0x0

    .line 104
    .local v0, "i":I
    const/4 v1, 0x0

    .line 105
    .local v1, "acc":I
    :goto_0
    if-ge v0, p0, :cond_0

    .line 106
    add-int/2addr v1, v0

    .line 107
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 110
    :cond_0
    add-int/lit8 v1, v1, -0x1

    .line 111
    add-int/lit8 v0, v0, -0x1

    .line 112
    if-gtz v0, :cond_0

    .line 113
    return v1
.end method
