.class public final Lfx/kotlin/collections/CollectionsKt;
.super Ljava/lang/Object;
.source "Collections.kt"


# annotations
.annotation system Ldalvik/annotation/SourceDebugExtension;
    value = "SMAP\nCollections.kt\nKotlin\n*S Kotlin\n*F\n+ 1 Collections.kt\nfx/kotlin/collections/CollectionsKt\n+ 2 Maps.kt\nkotlin/collections/MapsKt__MapsKt\n+ 3 _Collections.kt\nkotlin/collections/CollectionsKt___CollectionsKt\n+ 4 fake.kt\nkotlin/jvm/internal/FakeKt\n+ 5 _Maps.kt\nkotlin/collections/MapsKt___MapsKt\n*L\n1#1,123:1\n460#2,7:124\n460#2,7:143\n777#3:131\n873#3,2:132\n1227#3:134\n1745#3:135\n1820#3,3:136\n1671#3:139\n1697#3,3:140\n1700#3,3:150\n2329#3,14:154\n1550#3:168\n1639#3,5:169\n2133#3,3:174\n2091#3,3:177\n1945#3,3:180\n3076#3,3:183\n2208#3,3:188\n2199#3,2:191\n3631#3,10:193\n1364#3,2:203\n1441#3,4:205\n1755#3:209\n1788#3,4:210\n1#4:153\n221#5,2:186\n*S KotlinDebug\n*F\n+ 1 Collections.kt\nfx/kotlin/collections/CollectionsKt\n*L\n22#1:124,7\n33#1:143,7\n30#1:131\n30#1:132,2\n31#1:134\n32#1:135\n32#1:136,3\n33#1:139\n33#1:140,3\n33#1:150,3\n35#1:154,14\n36#1:168\n36#1:169,5\n37#1:174,3\n38#1:177,3\n38#1:180,3\n38#1:183,3\n42#1:188,3\n55#1:191,2\n56#1:193,10\n69#1:203,2\n69#1:205,4\n70#1:209\n70#1:210,4\n41#1:186,2\n*E\n"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000&\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010 \n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0010$\n\u0002\u0008\u0008\n\u0002\u0010\u0002\u001a\u0006\u0010\u0000\u001a\u00020\u0001\u001a\u0014\u0010\u0002\u001a\u00020\u00032\u000c\u0010\u0004\u001a\u0008\u0012\u0004\u0012\u00020\u00060\u0005\u001a(\u0010\u0007\u001a\u00020\u00012\u000c\u0010\u0004\u001a\u0008\u0012\u0004\u0012\u00020\u00060\u00052\u0012\u0010\u0008\u001a\u000e\u0012\u0004\u0012\u00020\u0003\u0012\u0004\u0012\u00020\u00010\t\u001a\u0006\u0010\n\u001a\u00020\u0003\u001a\u000e\u0010\u000b\u001a\u00020\u00012\u0006\u0010\u000c\u001a\u00020\u0001\u001a\u0006\u0010\r\u001a\u00020\u0001\u001a*\u0010\u000e\u001a\u00020\u00012\u000e\u0010\u000f\u001a\n\u0012\u0006\u0012\u0004\u0018\u00010\u00010\u00052\u0012\u0010\u0008\u001a\u000e\u0012\u0004\u0012\u00020\u0003\u0012\u0004\u0012\u00020\u00010\t\u001a\u0006\u0010\u0010\u001a\u00020\u0003\u001a\u0006\u0010\u0011\u001a\u00020\u0012"
    }
    d2 = {
        "factories",
        "",
        "chains",
        "",
        "people",
        "",
        "Lfx/kotlin/collections/Person;",
        "destructuring",
        "m",
        "",
        "pairs",
        "sequences",
        "n",
        "mutation",
        "nulls",
        "xs",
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
.method public static final chains(Ljava/util/List;)Ljava/lang/String;
    .registers 21
    .param p0, "people"    # Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Lfx/kotlin/collections/Person;",
            ">;)",
            "Ljava/lang/String;"
        }
    .end annotation

    move-object/from16 v0, p0

    const-string v1, "people"

    invoke-static {v0, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 29
    move-object v1, v0

    check-cast v1, Ljava/lang/Iterable;

    .line 30
    nop

    .local v1, "$this$filter$iv":Ljava/lang/Iterable;
    const/4 v2, 0x0

    .line 131
    .local v2, "$i$f$filter":I
    new-instance v3, Ljava/util/ArrayList;

    invoke-direct {v3}, Ljava/util/ArrayList;-><init>()V

    check-cast v3, Ljava/util/Collection;

    .local v3, "destination$iv$iv":Ljava/util/Collection;
    move-object v4, v1

    .local v4, "$this$filterTo$iv$iv":Ljava/lang/Iterable;
    const/4 v5, 0x0

    .line 132
    .local v5, "$i$f$filterTo":I
    invoke-interface {v4}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v6

    :cond_0
    :goto_0
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v7

    const/4 v9, 0x1

    if-eqz v7, :cond_2

    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v7

    .local v7, "element$iv$iv":Ljava/lang/Object;
    move-object v10, v7

    check-cast v10, Lfx/kotlin/collections/Person;

    .local v10, "it":Lfx/kotlin/collections/Person;
    const/4 v11, 0x0

    .line 30
    .local v11, "$i$a$-filter-CollectionsKt$chains$names$1":I
    invoke-virtual {v10}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v12

    const/16 v13, 0x12

    if-lt v12, v13, :cond_1

    move v8, v9

    goto :goto_1

    :cond_1
    const/4 v8, 0x0

    .line 132
    .end local v10    # "it":Lfx/kotlin/collections/Person;
    .end local v11    # "$i$a$-filter-CollectionsKt$chains$names$1":I
    :goto_1
    if-eqz v8, :cond_0

    invoke-interface {v3, v7}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_0

    .line 133
    .end local v7    # "element$iv$iv":Ljava/lang/Object;
    :cond_2
    nop

    .end local v3    # "destination$iv$iv":Ljava/util/Collection;
    .end local v4    # "$this$filterTo$iv$iv":Ljava/lang/Iterable;
    .end local v5    # "$i$f$filterTo":I
    check-cast v3, Ljava/util/List;

    .line 131
    nop

    .end local v1    # "$this$filter$iv":Ljava/lang/Iterable;
    .end local v2    # "$i$f$filter":I
    check-cast v3, Ljava/lang/Iterable;

    .line 31
    nop

    .local v3, "$this$sortedBy$iv":Ljava/lang/Iterable;
    const/4 v1, 0x0

    .line 134
    .local v1, "$i$f$sortedBy":I
    new-instance v2, Lfx/kotlin/collections/CollectionsKt$chains$$inlined$sortedBy$1;

    invoke-direct {v2}, Lfx/kotlin/collections/CollectionsKt$chains$$inlined$sortedBy$1;-><init>()V

    check-cast v2, Ljava/util/Comparator;

    invoke-static {v3, v2}, Lkotlin/collections/CollectionsKt;->sortedWith(Ljava/lang/Iterable;Ljava/util/Comparator;)Ljava/util/List;

    move-result-object v1

    .end local v1    # "$i$f$sortedBy":I
    .end local v3    # "$this$sortedBy$iv":Ljava/lang/Iterable;
    check-cast v1, Ljava/lang/Iterable;

    .line 32
    nop

    .local v1, "$this$map$iv":Ljava/lang/Iterable;
    const/4 v2, 0x0

    .line 135
    .local v2, "$i$f$map":I
    new-instance v3, Ljava/util/ArrayList;

    const/16 v4, 0xa

    invoke-static {v1, v4}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v4

    invoke-direct {v3, v4}, Ljava/util/ArrayList;-><init>(I)V

    check-cast v3, Ljava/util/Collection;

    .local v3, "destination$iv$iv":Ljava/util/Collection;
    move-object v4, v1

    .local v4, "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    const/4 v5, 0x0

    .line 136
    .local v5, "$i$f$mapTo":I
    invoke-interface {v4}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v6

    :goto_2
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v7

    if-eqz v7, :cond_3

    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v7

    .line 137
    .local v7, "item$iv$iv":Ljava/lang/Object;
    move-object v10, v7

    check-cast v10, Lfx/kotlin/collections/Person;

    .restart local v10    # "it":Lfx/kotlin/collections/Person;
    const/4 v11, 0x0

    .line 32
    .local v11, "$i$a$-map-CollectionsKt$chains$names$3":I
    invoke-virtual {v10}, Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;

    move-result-object v12

    sget-object v13, Ljava/util/Locale;->ROOT:Ljava/util/Locale;

    invoke-virtual {v12, v13}, Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;

    move-result-object v12

    const-string v13, "toUpperCase(...)"

    invoke-static {v12, v13}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullExpressionValue(Ljava/lang/Object;Ljava/lang/String;)V

    .line 137
    .end local v10    # "it":Lfx/kotlin/collections/Person;
    .end local v11    # "$i$a$-map-CollectionsKt$chains$names$3":I
    invoke-interface {v3, v12}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    goto :goto_2

    .line 138
    .end local v7    # "item$iv$iv":Ljava/lang/Object;
    :cond_3
    nop

    .end local v3    # "destination$iv$iv":Ljava/util/Collection;
    .end local v4    # "$this$mapTo$iv$iv":Ljava/lang/Iterable;
    .end local v5    # "$i$f$mapTo":I
    check-cast v3, Ljava/util/List;

    .line 135
    nop

    .line 32
    .end local v1    # "$this$map$iv":Ljava/lang/Iterable;
    .end local v2    # "$i$f$map":I
    nop

    .line 29
    nop

    .line 33
    .local v3, "names":Ljava/util/List;
    move-object v1, v0

    check-cast v1, Ljava/lang/Iterable;

    .local v1, "$this$groupBy$iv":Ljava/lang/Iterable;
    const/4 v2, 0x0

    .line 139
    .local v2, "$i$f$groupBy":I
    new-instance v4, Ljava/util/LinkedHashMap;

    invoke-direct {v4}, Ljava/util/LinkedHashMap;-><init>()V

    check-cast v4, Ljava/util/Map;

    .local v4, "destination$iv$iv":Ljava/util/Map;
    move-object v5, v1

    .local v5, "$this$groupByTo$iv$iv":Ljava/lang/Iterable;
    const/4 v6, 0x0

    .line 140
    .local v6, "$i$f$groupByTo":I
    invoke-interface {v5}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v7

    :goto_3
    invoke-interface {v7}, Ljava/util/Iterator;->hasNext()Z

    move-result v10

    if-eqz v10, :cond_5

    invoke-interface {v7}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v10

    .line 141
    .local v10, "element$iv$iv":Ljava/lang/Object;
    move-object v11, v10

    check-cast v11, Lfx/kotlin/collections/Person;

    .local v11, "it":Lfx/kotlin/collections/Person;
    const/4 v12, 0x0

    .line 33
    .local v12, "$i$a$-groupBy-CollectionsKt$chains$byCity$1":I
    invoke-virtual {v11}, Lfx/kotlin/collections/Person;->getCity()Ljava/lang/String;

    move-result-object v11

    .line 141
    .end local v11    # "it":Lfx/kotlin/collections/Person;
    .end local v12    # "$i$a$-groupBy-CollectionsKt$chains$byCity$1":I
    nop

    .line 142
    .local v11, "key$iv$iv":Ljava/lang/Object;
    move-object v12, v11

    .local v12, "key$iv$iv$iv":Ljava/lang/Object;
    move-object v13, v4

    .local v13, "$this$getOrPut$iv$iv$iv":Ljava/util/Map;
    const/4 v14, 0x0

    .line 143
    .local v14, "$i$f$getOrPut":I
    invoke-interface {v13, v12}, Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v15

    .line 144
    .local v15, "value$iv$iv$iv":Ljava/lang/Object;
    if-nez v15, :cond_4

    .line 145
    const/16 v16, 0x0

    .line 142
    .local v16, "$i$a$-getOrPut-CollectionsKt___CollectionsKt$groupByTo$list$1$iv$iv":I
    new-instance v17, Ljava/util/ArrayList;

    invoke-direct/range {v17 .. v17}, Ljava/util/ArrayList;-><init>()V

    check-cast v17, Ljava/util/List;

    .line 145
    .end local v16    # "$i$a$-getOrPut-CollectionsKt___CollectionsKt$groupByTo$list$1$iv$iv":I
    move-object/from16 v16, v17

    .line 146
    .local v16, "answer$iv$iv$iv":Ljava/lang/Object;
    move-object/from16 v8, v16

    .end local v16    # "answer$iv$iv$iv":Ljava/lang/Object;
    .local v8, "answer$iv$iv$iv":Ljava/lang/Object;
    invoke-interface {v13, v12, v8}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 147
    nop

    .end local v8    # "answer$iv$iv$iv":Ljava/lang/Object;
    goto :goto_4

    .line 149
    :cond_4
    move-object/from16 v16, v15

    .line 144
    :goto_4
    nop

    .line 142
    .end local v12    # "key$iv$iv$iv":Ljava/lang/Object;
    .end local v13    # "$this$getOrPut$iv$iv$iv":Ljava/util/Map;
    .end local v14    # "$i$f$getOrPut":I
    .end local v15    # "value$iv$iv$iv":Ljava/lang/Object;
    move-object/from16 v8, v16

    check-cast v8, Ljava/util/List;

    .line 150
    .local v8, "list$iv$iv":Ljava/util/List;
    invoke-interface {v8, v10}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    goto :goto_3

    .line 152
    .end local v8    # "list$iv$iv":Ljava/util/List;
    .end local v10    # "element$iv$iv":Ljava/lang/Object;
    .end local v11    # "key$iv$iv":Ljava/lang/Object;
    :cond_5
    nop

    .line 139
    .end local v4    # "destination$iv$iv":Ljava/util/Map;
    .end local v5    # "$this$groupByTo$iv$iv":Ljava/lang/Iterable;
    .end local v6    # "$i$f$groupByTo":I
    nop

    .line 33
    .end local v1    # "$this$groupBy$iv":Ljava/lang/Iterable;
    .end local v2    # "$i$f$groupBy":I
    nop

    .line 34
    .local v4, "byCity":Ljava/util/Map;
    move-object v1, v0

    check-cast v1, Ljava/lang/Iterable;

    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v1

    const/4 v2, 0x0

    :goto_5
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v5

    if-eqz v5, :cond_6

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Lfx/kotlin/collections/Person;

    .line 153
    nop

    .local v5, "it":Lfx/kotlin/collections/Person;
    const/4 v6, 0x0

    .line 34
    .local v6, "$i$a$-sumOfInt-CollectionsKt$chains$totalAge$1":I
    invoke-virtual {v5}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v5

    .end local v5    # "it":Lfx/kotlin/collections/Person;
    .end local v6    # "$i$a$-sumOfInt-CollectionsKt$chains$totalAge$1":I
    add-int/2addr v2, v5

    goto :goto_5

    .line 35
    .local v2, "totalAge":I
    :cond_6
    move-object v1, v0

    check-cast v1, Ljava/lang/Iterable;

    .local v1, "$this$maxByOrNull$iv":Ljava/lang/Iterable;
    const/4 v5, 0x0

    .line 154
    .local v5, "$i$f$maxByOrNull":I
    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v6

    .line 155
    .local v6, "iterator$iv":Ljava/util/Iterator;
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v7

    if-nez v7, :cond_7

    const/4 v7, 0x0

    goto :goto_7

    .line 156
    :cond_7
    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v7

    .line 157
    .local v7, "maxElem$iv":Ljava/lang/Object;
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v8

    if-nez v8, :cond_8

    goto :goto_7

    .line 158
    :cond_8
    move-object v8, v7

    check-cast v8, Lfx/kotlin/collections/Person;

    .local v8, "it":Lfx/kotlin/collections/Person;
    const/4 v10, 0x0

    .line 35
    .local v10, "$i$a$-maxByOrNull-CollectionsKt$chains$oldest$1":I
    invoke-virtual {v8}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v8

    .line 158
    .end local v8    # "it":Lfx/kotlin/collections/Person;
    .end local v10    # "$i$a$-maxByOrNull-CollectionsKt$chains$oldest$1":I
    nop

    .line 160
    .local v8, "maxValue$iv":I
    :goto_6
    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v10

    .line 161
    .local v10, "e$iv":Ljava/lang/Object;
    move-object v11, v10

    check-cast v11, Lfx/kotlin/collections/Person;

    .local v11, "it":Lfx/kotlin/collections/Person;
    const/4 v12, 0x0

    .line 35
    .local v12, "$i$a$-maxByOrNull-CollectionsKt$chains$oldest$1":I
    invoke-virtual {v11}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v11

    .line 161
    .end local v11    # "it":Lfx/kotlin/collections/Person;
    .end local v12    # "$i$a$-maxByOrNull-CollectionsKt$chains$oldest$1":I
    nop

    .line 162
    .local v11, "v$iv":I
    if-ge v8, v11, :cond_9

    .line 163
    move-object v7, v10

    .line 164
    move v8, v11

    .line 166
    .end local v10    # "e$iv":Ljava/lang/Object;
    .end local v11    # "v$iv":I
    :cond_9
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v10

    if-nez v10, :cond_1b

    .line 167
    nop

    .line 35
    .end local v1    # "$this$maxByOrNull$iv":Ljava/lang/Iterable;
    .end local v5    # "$i$f$maxByOrNull":I
    .end local v6    # "iterator$iv":Ljava/util/Iterator;
    .end local v7    # "maxElem$iv":Ljava/lang/Object;
    .end local v8    # "maxValue$iv":I
    :goto_7
    move-object v1, v7

    check-cast v1, Lfx/kotlin/collections/Person;

    .line 36
    .local v1, "oldest":Lfx/kotlin/collections/Person;
    move-object v5, v0

    check-cast v5, Ljava/lang/Iterable;

    .local v5, "$this$flatMap$iv":Ljava/lang/Iterable;
    const/4 v6, 0x0

    .line 168
    .local v6, "$i$f$flatMap":I
    new-instance v7, Ljava/util/ArrayList;

    invoke-direct {v7}, Ljava/util/ArrayList;-><init>()V

    check-cast v7, Ljava/util/Collection;

    .local v7, "destination$iv$iv":Ljava/util/Collection;
    move-object v8, v5

    .local v8, "$this$flatMapTo$iv$iv":Ljava/lang/Iterable;
    const/4 v10, 0x0

    .line 169
    .local v10, "$i$f$flatMapTo":I
    invoke-interface {v8}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v11

    :goto_8
    invoke-interface {v11}, Ljava/util/Iterator;->hasNext()Z

    move-result v12

    if-eqz v12, :cond_a

    invoke-interface {v11}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v12

    .line 170
    .local v12, "element$iv$iv":Ljava/lang/Object;
    move-object v13, v12

    check-cast v13, Lfx/kotlin/collections/Person;

    .local v13, "it":Lfx/kotlin/collections/Person;
    const/4 v14, 0x0

    .line 36
    .local v14, "$i$a$-flatMap-CollectionsKt$chains$initials$1":I
    invoke-virtual {v13}, Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;

    move-result-object v15

    check-cast v15, Ljava/lang/CharSequence;

    invoke-static {v15}, Lkotlin/text/StringsKt;->toList(Ljava/lang/CharSequence;)Ljava/util/List;

    move-result-object v15

    check-cast v15, Ljava/lang/Iterable;

    .line 170
    .end local v13    # "it":Lfx/kotlin/collections/Person;
    .end local v14    # "$i$a$-flatMap-CollectionsKt$chains$initials$1":I
    nop

    .line 171
    .local v15, "list$iv$iv":Ljava/lang/Iterable;
    invoke-static {v7, v15}, Lkotlin/collections/CollectionsKt;->addAll(Ljava/util/Collection;Ljava/lang/Iterable;)Z

    goto :goto_8

    .line 173
    .end local v12    # "element$iv$iv":Ljava/lang/Object;
    .end local v15    # "list$iv$iv":Ljava/lang/Iterable;
    :cond_a
    nop

    .end local v7    # "destination$iv$iv":Ljava/util/Collection;
    .end local v8    # "$this$flatMapTo$iv$iv":Ljava/lang/Iterable;
    .end local v10    # "$i$f$flatMapTo":I
    check-cast v7, Ljava/util/List;

    .line 168
    nop

    .end local v5    # "$this$flatMap$iv":Ljava/lang/Iterable;
    .end local v6    # "$i$f$flatMap":I
    check-cast v7, Ljava/lang/Iterable;

    .line 36
    invoke-static {v7}, Lkotlin/collections/CollectionsKt;->distinct(Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v5

    check-cast v5, Ljava/lang/Iterable;

    const/4 v6, 0x3

    invoke-static {v5, v6}, Lkotlin/collections/CollectionsKt;->take(Ljava/lang/Iterable;I)Ljava/util/List;

    move-result-object v5

    .line 37
    .local v5, "initials":Ljava/util/List;
    move-object v6, v0

    check-cast v6, Ljava/lang/Iterable;

    .local v6, "$this$fold$iv":Ljava/lang/Iterable;
    const/4 v7, 0x0

    .local v7, "initial$iv":I
    const/4 v8, 0x0

    .line 174
    .local v8, "$i$f$fold":I
    move v10, v7

    .line 175
    .local v10, "accumulator$iv":I
    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v11

    :goto_9
    invoke-interface {v11}, Ljava/util/Iterator;->hasNext()Z

    move-result v12

    if-eqz v12, :cond_b

    invoke-interface {v11}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v12

    .local v12, "element$iv":Ljava/lang/Object;
    move-object v13, v12

    check-cast v13, Lfx/kotlin/collections/Person;

    .local v13, "p":Lfx/kotlin/collections/Person;
    move v14, v10

    .local v14, "acc":I
    const/4 v15, 0x0

    .line 37
    .local v15, "$i$a$-fold-CollectionsKt$chains$folded$1":I
    invoke-virtual {v13}, Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;

    move-result-object v16

    invoke-virtual/range {v16 .. v16}, Ljava/lang/String;->length()I

    move-result v16

    add-int v14, v14, v16

    .line 175
    .end local v13    # "p":Lfx/kotlin/collections/Person;
    .end local v14    # "acc":I
    .end local v15    # "$i$a$-fold-CollectionsKt$chains$folded$1":I
    move v10, v14

    .end local v12    # "element$iv":Ljava/lang/Object;
    goto :goto_9

    .line 176
    :cond_b
    nop

    .line 37
    .end local v6    # "$this$fold$iv":Ljava/lang/Iterable;
    .end local v7    # "initial$iv":I
    .end local v8    # "$i$f$fold":I
    .end local v10    # "accumulator$iv":I
    nop

    .line 38
    .local v10, "folded":I
    move-object v6, v0

    check-cast v6, Ljava/lang/Iterable;

    .local v6, "$this$any$iv":Ljava/lang/Iterable;
    const/4 v7, 0x0

    .line 177
    .local v7, "$i$f$any":I
    instance-of v8, v6, Ljava/util/Collection;

    if-eqz v8, :cond_c

    move-object v8, v6

    check-cast v8, Ljava/util/Collection;

    invoke-interface {v8}, Ljava/util/Collection;->isEmpty()Z

    move-result v8

    if-eqz v8, :cond_c

    const/4 v6, 0x0

    goto :goto_a

    .line 178
    :cond_c
    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v8

    :cond_d
    invoke-interface {v8}, Ljava/util/Iterator;->hasNext()Z

    move-result v11

    if-eqz v11, :cond_e

    invoke-interface {v8}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v11

    .local v11, "element$iv":Ljava/lang/Object;
    move-object v12, v11

    check-cast v12, Lfx/kotlin/collections/Person;

    .local v12, "it":Lfx/kotlin/collections/Person;
    const/4 v13, 0x0

    .line 38
    .local v13, "$i$a$-any-CollectionsKt$chains$any$1":I
    invoke-virtual {v12}, Lfx/kotlin/collections/Person;->getCity()Ljava/lang/String;

    move-result-object v14

    const-string v15, "Oslo"

    invoke-static {v14, v15}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v12

    .line 178
    .end local v12    # "it":Lfx/kotlin/collections/Person;
    .end local v13    # "$i$a$-any-CollectionsKt$chains$any$1":I
    if-eqz v12, :cond_d

    move v6, v9

    goto :goto_a

    .line 179
    .end local v11    # "element$iv":Ljava/lang/Object;
    :cond_e
    const/4 v6, 0x0

    .line 38
    .end local v6    # "$this$any$iv":Ljava/lang/Iterable;
    .end local v7    # "$i$f$any":I
    :goto_a
    if-eqz v6, :cond_17

    move-object v6, v0

    check-cast v6, Ljava/lang/Iterable;

    .local v6, "$this$all$iv":Ljava/lang/Iterable;
    const/4 v7, 0x0

    .line 180
    .local v7, "$i$f$all":I
    instance-of v8, v6, Ljava/util/Collection;

    if-eqz v8, :cond_f

    move-object v8, v6

    check-cast v8, Ljava/util/Collection;

    invoke-interface {v8}, Ljava/util/Collection;->isEmpty()Z

    move-result v8

    if-eqz v8, :cond_f

    move v6, v9

    goto :goto_c

    .line 181
    :cond_f
    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v8

    :cond_10
    invoke-interface {v8}, Ljava/util/Iterator;->hasNext()Z

    move-result v11

    if-eqz v11, :cond_12

    invoke-interface {v8}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v11

    .restart local v11    # "element$iv":Ljava/lang/Object;
    move-object v12, v11

    check-cast v12, Lfx/kotlin/collections/Person;

    .restart local v12    # "it":Lfx/kotlin/collections/Person;
    const/4 v13, 0x0

    .line 38
    .local v13, "$i$a$-all-CollectionsKt$chains$any$2":I
    invoke-virtual {v12}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v14

    if-lez v14, :cond_11

    move v12, v9

    goto :goto_b

    :cond_11
    const/4 v12, 0x0

    .line 181
    .end local v12    # "it":Lfx/kotlin/collections/Person;
    .end local v13    # "$i$a$-all-CollectionsKt$chains$any$2":I
    :goto_b
    if-nez v12, :cond_10

    const/4 v6, 0x0

    goto :goto_c

    .line 182
    .end local v11    # "element$iv":Ljava/lang/Object;
    :cond_12
    move v6, v9

    .line 38
    .end local v6    # "$this$all$iv":Ljava/lang/Iterable;
    .end local v7    # "$i$f$all":I
    :goto_c
    if-eqz v6, :cond_17

    move-object v6, v0

    check-cast v6, Ljava/lang/Iterable;

    .local v6, "$this$none$iv":Ljava/lang/Iterable;
    const/4 v7, 0x0

    .line 183
    .local v7, "$i$f$none":I
    instance-of v8, v6, Ljava/util/Collection;

    if-eqz v8, :cond_13

    move-object v8, v6

    check-cast v8, Ljava/util/Collection;

    invoke-interface {v8}, Ljava/util/Collection;->isEmpty()Z

    move-result v8

    if-eqz v8, :cond_13

    move v6, v9

    goto :goto_e

    .line 184
    :cond_13
    invoke-interface {v6}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v8

    :cond_14
    invoke-interface {v8}, Ljava/util/Iterator;->hasNext()Z

    move-result v11

    if-eqz v11, :cond_16

    invoke-interface {v8}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v11

    .restart local v11    # "element$iv":Ljava/lang/Object;
    move-object v12, v11

    check-cast v12, Lfx/kotlin/collections/Person;

    .restart local v12    # "it":Lfx/kotlin/collections/Person;
    const/4 v13, 0x0

    .line 38
    .local v13, "$i$a$-none-CollectionsKt$chains$any$3":I
    invoke-virtual {v12}, Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;

    move-result-object v14

    check-cast v14, Ljava/lang/CharSequence;

    invoke-interface {v14}, Ljava/lang/CharSequence;->length()I

    move-result v14

    if-nez v14, :cond_15

    move v14, v9

    goto :goto_d

    :cond_15
    const/4 v14, 0x0

    .line 184
    .end local v12    # "it":Lfx/kotlin/collections/Person;
    .end local v13    # "$i$a$-none-CollectionsKt$chains$any$3":I
    :goto_d
    if-eqz v14, :cond_14

    const/4 v6, 0x0

    goto :goto_e

    .line 185
    .end local v11    # "element$iv":Ljava/lang/Object;
    :cond_16
    move v6, v9

    .line 38
    .end local v6    # "$this$none$iv":Ljava/lang/Iterable;
    .end local v7    # "$i$f$none":I
    :goto_e
    if-eqz v6, :cond_17

    move v8, v9

    goto :goto_f

    :cond_17
    const/4 v8, 0x0

    .line 39
    .local v8, "any":Z
    :goto_f
    move-object v11, v0

    check-cast v11, Ljava/lang/Iterable;

    const-string v6, ";"

    move-object v12, v6

    check-cast v12, Ljava/lang/CharSequence;

    const-string v6, "<"

    move-object v13, v6

    check-cast v13, Ljava/lang/CharSequence;

    const-string v6, ">"

    move-object v14, v6

    check-cast v14, Ljava/lang/CharSequence;

    new-instance v17, Lfx/kotlin/collections/CollectionsKt$3;

    invoke-direct/range {v17 .. v17}, Lfx/kotlin/collections/CollectionsKt$3;-><init>()V

    const/16 v18, 0x18

    const/16 v19, 0x0

    const/4 v15, 0x0

    const/16 v16, 0x0

    invoke-static/range {v11 .. v19}, Lkotlin/collections/CollectionsKt;->joinToString$default(Ljava/lang/Iterable;Ljava/lang/CharSequence;Ljava/lang/CharSequence;Ljava/lang/CharSequence;ILjava/lang/CharSequence;Lkotlin/jvm/functions/Function1;ILjava/lang/Object;)Ljava/lang/String;

    move-result-object v6

    .line 40
    .local v6, "joined":Ljava/lang/String;
    new-instance v7, Ljava/lang/StringBuilder;

    invoke-direct {v7}, Ljava/lang/StringBuilder;-><init>()V

    .line 41
    .local v7, "sb":Ljava/lang/StringBuilder;
    move-object v9, v4

    .local v9, "$this$forEach$iv":Ljava/util/Map;
    const/4 v11, 0x0

    .line 186
    .local v11, "$i$f$forEach":I
    invoke-interface {v9}, Ljava/util/Map;->entrySet()Ljava/util/Set;

    move-result-object v12

    invoke-interface {v12}, Ljava/util/Set;->iterator()Ljava/util/Iterator;

    move-result-object v12

    :goto_10
    invoke-interface {v12}, Ljava/util/Iterator;->hasNext()Z

    move-result v13

    if-eqz v13, :cond_18

    invoke-interface {v12}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v13

    check-cast v13, Ljava/util/Map$Entry;

    .local v13, "element$iv":Ljava/util/Map$Entry;
    const/4 v14, 0x0

    .local v14, "$i$a$-forEach-CollectionsKt$chains$1":I
    invoke-interface {v13}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;

    move-result-object v15

    check-cast v15, Ljava/lang/String;

    .local v15, "city":Ljava/lang/String;
    invoke-interface {v13}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;

    move-result-object v16

    check-cast v16, Ljava/util/List;

    .line 41
    .local v16, "members":Ljava/util/List;
    invoke-virtual {v7, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    move-object/from16 v17, v9

    .end local v9    # "$this$forEach$iv":Ljava/util/Map;
    .local v17, "$this$forEach$iv":Ljava/util/Map;
    invoke-interface/range {v16 .. v16}, Ljava/util/List;->size()I

    move-result v9

    invoke-virtual {v0, v9}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    .line 186
    .end local v14    # "$i$a$-forEach-CollectionsKt$chains$1":I
    .end local v15    # "city":Ljava/lang/String;
    .end local v16    # "members":Ljava/util/List;
    move-object/from16 v0, p0

    move-object/from16 v9, v17

    .end local v13    # "element$iv":Ljava/util/Map$Entry;
    goto :goto_10

    .line 187
    .end local v17    # "$this$forEach$iv":Ljava/util/Map;
    .restart local v9    # "$this$forEach$iv":Ljava/util/Map;
    :cond_18
    move-object/from16 v17, v9

    .line 42
    .end local v9    # "$this$forEach$iv":Ljava/util/Map;
    .end local v11    # "$i$f$forEach":I
    move-object v0, v3

    check-cast v0, Ljava/lang/Iterable;

    .local v0, "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    const/4 v9, 0x0

    .line 188
    .local v9, "$i$f$forEachIndexed":I
    const/4 v11, 0x0

    .line 189
    .local v11, "index$iv":I
    invoke-interface {v0}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v12

    :goto_11
    invoke-interface {v12}, Ljava/util/Iterator;->hasNext()Z

    move-result v13

    if-eqz v13, :cond_1a

    invoke-interface {v12}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v13

    .local v13, "item$iv":Ljava/lang/Object;
    add-int/lit8 v14, v11, 0x1

    .end local v11    # "index$iv":I
    .local v14, "index$iv":I
    if-gez v11, :cond_19

    invoke-static {}, Lkotlin/collections/CollectionsKt;->throwIndexOverflow()V

    :cond_19
    move-object v15, v13

    check-cast v15, Ljava/lang/String;

    .local v11, "i":I
    .local v15, "n":Ljava/lang/String;
    const/16 v16, 0x0

    .line 42
    .local v16, "$i$a$-forEachIndexed-CollectionsKt$chains$2":I
    move-object/from16 v17, v0

    .end local v0    # "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    .local v17, "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    invoke-virtual {v7, v11}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v15}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 189
    .end local v11    # "i":I
    .end local v15    # "n":Ljava/lang/String;
    .end local v16    # "$i$a$-forEachIndexed-CollectionsKt$chains$2":I
    move v11, v14

    move-object/from16 v0, v17

    .end local v13    # "item$iv":Ljava/lang/Object;
    goto :goto_11

    .line 190
    .end local v14    # "index$iv":I
    .end local v17    # "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    .restart local v0    # "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    .local v11, "index$iv":I
    :cond_1a
    move-object/from16 v17, v0

    .line 43
    .end local v0    # "$this$forEachIndexed$iv":Ljava/lang/Iterable;
    .end local v9    # "$i$f$forEachIndexed":I
    .end local v11    # "index$iv":I
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v10}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v8}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0

    .line 166
    .end local v10    # "folded":I
    .local v1, "$this$maxByOrNull$iv":Ljava/lang/Iterable;
    .local v5, "$i$f$maxByOrNull":I
    .local v6, "iterator$iv":Ljava/util/Iterator;
    .local v7, "maxElem$iv":Ljava/lang/Object;
    .local v8, "maxValue$iv":I
    :cond_1b
    move-object/from16 v0, p0

    goto/16 :goto_6
.end method

.method static final chains$lambda$11(Lfx/kotlin/collections/Person;)Ljava/lang/CharSequence;
    .registers 4
    .param p0, "it"    # Lfx/kotlin/collections/Person;

    const-string v0, "it"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 39
    invoke-virtual {p0}, Lfx/kotlin/collections/Person;->getName()Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p0}, Lfx/kotlin/collections/Person;->getAge()I

    move-result v1

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, ":"

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    check-cast v0, Ljava/lang/CharSequence;

    return-object v0
.end method

.method public static final destructuring(Ljava/util/List;Ljava/util/Map;)I
    .registers 27
    .param p0, "people"    # Ljava/util/List;
    .param p1, "m"    # Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Lfx/kotlin/collections/Person;",
            ">;",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    move-object/from16 v0, p0

    const-string v1, "people"

    invoke-static {v0, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v1, "m"

    move-object/from16 v2, p1

    invoke-static {v2, v1}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 48
    const/4 v1, 0x0

    invoke-interface {v0, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Lfx/kotlin/collections/Person;

    invoke-virtual {v3}, Lfx/kotlin/collections/Person;->component1()Ljava/lang/String;

    move-result-object v4

    .local v4, "name":Ljava/lang/String;
    invoke-virtual {v3}, Lfx/kotlin/collections/Person;->component2()I

    move-result v5

    .local v5, "age":I
    invoke-virtual {v3}, Lfx/kotlin/collections/Person;->component3()Ljava/lang/String;

    move-result-object v3

    .line 49
    .local v3, "city":Ljava/lang/String;
    new-instance v6, Lkotlin/Triple;

    const/4 v7, 0x1

    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v8

    const-wide/high16 v9, 0x4008000000000000L    # 3.0

    invoke-static {v9, v10}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;

    move-result-object v9

    const-string v10, "skip"

    invoke-direct {v6, v8, v10, v9}, Lkotlin/Triple;-><init>(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)V

    invoke-virtual {v6}, Lkotlin/Triple;->component1()Ljava/lang/Object;

    move-result-object v8

    check-cast v8, Ljava/lang/Number;

    invoke-virtual {v8}, Ljava/lang/Number;->intValue()I

    move-result v8

    .local v8, "first":I
    invoke-virtual {v6}, Lkotlin/Triple;->component3()Ljava/lang/Object;

    move-result-object v6

    check-cast v6, Ljava/lang/Number;

    invoke-virtual {v6}, Ljava/lang/Number;->doubleValue()D

    move-result-wide v9

    .line 50
    .local v9, "third":D
    const/4 v6, 0x2

    invoke-static {v6}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v6

    const-string v11, "a"

    invoke-static {v11, v6}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v6

    .line 51
    .local v6, "pair":Lkotlin/Pair;
    invoke-virtual {v6}, Lkotlin/Pair;->component1()Ljava/lang/Object;

    move-result-object v11

    check-cast v11, Ljava/lang/String;

    .local v11, "k":Ljava/lang/String;
    invoke-virtual {v6}, Lkotlin/Pair;->component2()Ljava/lang/Object;

    move-result-object v12

    check-cast v12, Ljava/lang/Number;

    invoke-virtual {v12}, Ljava/lang/Number;->intValue()I

    move-result v12

    .line 52
    .local v12, "v":I
    const/16 v13, 0xa

    invoke-static {v13}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v14

    const/16 v15, 0x14

    invoke-static {v15}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v15

    filled-new-array {v14, v15}, [Ljava/lang/Integer;

    move-result-object v14

    invoke-static {v14}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v14

    invoke-interface {v14, v1}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v15

    check-cast v15, Ljava/lang/Number;

    invoke-virtual {v15}, Ljava/lang/Number;->intValue()I

    move-result v15

    .local v15, "x":I
    invoke-interface {v14, v7}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v14

    check-cast v14, Ljava/lang/Number;

    invoke-virtual {v14}, Ljava/lang/Number;->intValue()I

    move-result v14

    .line 53
    .local v14, "y":I
    const/16 v16, 0x0

    .local v16, "acc":I
    invoke-virtual {v4}, Ljava/lang/String;->length()I

    move-result v17

    add-int v17, v17, v5

    invoke-virtual {v3}, Ljava/lang/String;->length()I

    move-result v18

    add-int v17, v17, v18

    add-int v17, v17, v8

    double-to-int v1, v9

    add-int v17, v17, v1

    invoke-virtual {v11}, Ljava/lang/String;->length()I

    move-result v1

    add-int v17, v17, v1

    add-int v17, v17, v12

    add-int v17, v17, v15

    add-int v17, v17, v14

    .line 54
    .end local v16    # "acc":I
    .local v17, "acc":I
    invoke-interface {v2}, Ljava/util/Map;->entrySet()Ljava/util/Set;

    move-result-object v1

    invoke-interface {v1}, Ljava/util/Set;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v16

    if-eqz v16, :cond_0

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v16

    check-cast v16, Ljava/util/Map$Entry;

    invoke-interface/range {v16 .. v16}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;

    move-result-object v19

    check-cast v19, Ljava/lang/String;

    .local v19, "key":Ljava/lang/String;
    invoke-interface/range {v16 .. v16}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;

    move-result-object v16

    check-cast v16, Ljava/lang/Number;

    invoke-virtual/range {v16 .. v16}, Ljava/lang/Number;->intValue()I

    move-result v16

    .local v16, "value":I
    invoke-virtual/range {v19 .. v19}, Ljava/lang/String;->length()I

    move-result v20

    add-int v20, v20, v16

    add-int v17, v17, v20

    .end local v16    # "value":I
    .end local v19    # "key":Ljava/lang/String;
    goto :goto_0

    .line 55
    :cond_0
    invoke-interface {v2}, Ljava/util/Map;->entrySet()Ljava/util/Set;

    move-result-object v1

    check-cast v1, Ljava/lang/Iterable;

    .local v1, "$this$forEach$iv":Ljava/lang/Iterable;
    const/16 v16, 0x0

    .line 191
    .local v16, "$i$f$forEach":I
    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v19

    :goto_1
    invoke-interface/range {v19 .. v19}, Ljava/util/Iterator;->hasNext()Z

    move-result v20

    if-eqz v20, :cond_1

    invoke-interface/range {v19 .. v19}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v20

    .local v20, "element$iv":Ljava/lang/Object;
    move-object/from16 v21, v20

    check-cast v21, Ljava/util/Map$Entry;

    const/16 v22, 0x0

    .local v22, "$i$a$-forEach-CollectionsKt$destructuring$1":I
    invoke-interface/range {v21 .. v21}, Ljava/util/Map$Entry;->getKey()Ljava/lang/Object;

    move-result-object v23

    check-cast v23, Ljava/lang/String;

    .local v23, "key":Ljava/lang/String;
    invoke-interface/range {v21 .. v21}, Ljava/util/Map$Entry;->getValue()Ljava/lang/Object;

    move-result-object v21

    check-cast v21, Ljava/lang/Number;

    invoke-virtual/range {v21 .. v21}, Ljava/lang/Number;->intValue()I

    move-result v21

    .line 55
    .local v21, "value":I
    invoke-virtual/range {v23 .. v23}, Ljava/lang/String;->length()I

    move-result v24

    mul-int v24, v24, v21

    add-int v17, v17, v24

    .line 191
    .end local v21    # "value":I
    .end local v22    # "$i$a$-forEach-CollectionsKt$destructuring$1":I
    .end local v23    # "key":Ljava/lang/String;
    nop

    .end local v20    # "element$iv":Ljava/lang/Object;
    goto :goto_1

    .line 192
    :cond_1
    nop

    .line 56
    .end local v1    # "$this$forEach$iv":Ljava/lang/Iterable;
    .end local v16    # "$i$f$forEach":I
    new-instance v1, Lkotlin/ranges/IntRange;

    invoke-direct {v1, v7, v13}, Lkotlin/ranges/IntRange;-><init>(II)V

    check-cast v1, Ljava/lang/Iterable;

    .local v1, "$this$partition$iv":Ljava/lang/Iterable;
    const/4 v13, 0x0

    .line 193
    .local v13, "$i$f$partition":I
    new-instance v16, Ljava/util/ArrayList;

    invoke-direct/range {v16 .. v16}, Ljava/util/ArrayList;-><init>()V

    move-object/from16 v19, v16

    .line 194
    .local v19, "first$iv":Ljava/util/ArrayList;
    new-instance v16, Ljava/util/ArrayList;

    invoke-direct/range {v16 .. v16}, Ljava/util/ArrayList;-><init>()V

    move-object/from16 v20, v16

    .line 195
    .local v20, "second$iv":Ljava/util/ArrayList;
    invoke-interface {v1}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v16

    :goto_2
    invoke-interface/range {v16 .. v16}, Ljava/util/Iterator;->hasNext()Z

    move-result v21

    if-eqz v21, :cond_4

    invoke-interface/range {v16 .. v16}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v7

    .line 196
    .local v7, "element$iv":Ljava/lang/Object;
    move-object/from16 v22, v7

    check-cast v22, Ljava/lang/Number;

    invoke-virtual/range {v22 .. v22}, Ljava/lang/Number;->intValue()I

    move-result v22

    .local v22, "it":I
    const/16 v23, 0x0

    .line 56
    .local v23, "$i$a$-partition-CollectionsKt$destructuring$2":I
    rem-int/lit8 v24, v22, 0x2

    if-nez v24, :cond_2

    const/16 v22, 0x1

    goto :goto_3

    :cond_2
    const/16 v22, 0x0

    .line 196
    .end local v22    # "it":I
    .end local v23    # "$i$a$-partition-CollectionsKt$destructuring$2":I
    :goto_3
    if-eqz v22, :cond_3

    .line 197
    move-object/from16 v0, v19

    .end local v19    # "first$iv":Ljava/util/ArrayList;
    .local v0, "first$iv":Ljava/util/ArrayList;
    invoke-virtual {v0, v7}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    move-object/from16 v19, v1

    move-object/from16 v1, v20

    goto :goto_4

    .line 199
    .end local v0    # "first$iv":Ljava/util/ArrayList;
    .restart local v19    # "first$iv":Ljava/util/ArrayList;
    :cond_3
    move-object/from16 v0, v19

    .end local v19    # "first$iv":Ljava/util/ArrayList;
    .restart local v0    # "first$iv":Ljava/util/ArrayList;
    move-object/from16 v19, v1

    move-object/from16 v1, v20

    .end local v20    # "second$iv":Ljava/util/ArrayList;
    .local v1, "second$iv":Ljava/util/ArrayList;
    .local v19, "$this$partition$iv":Ljava/lang/Iterable;
    invoke-virtual {v1, v7}, Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z

    :goto_4
    move-object/from16 v20, v1

    move-object/from16 v1, v19

    const/4 v7, 0x1

    move-object/from16 v19, v0

    move-object/from16 v0, p0

    goto :goto_2

    .line 202
    .end local v0    # "first$iv":Ljava/util/ArrayList;
    .end local v7    # "element$iv":Ljava/lang/Object;
    .local v1, "$this$partition$iv":Ljava/lang/Iterable;
    .local v19, "first$iv":Ljava/util/ArrayList;
    .restart local v20    # "second$iv":Ljava/util/ArrayList;
    :cond_4
    move-object/from16 v0, v19

    move-object/from16 v19, v1

    move-object/from16 v1, v20

    .end local v20    # "second$iv":Ljava/util/ArrayList;
    .restart local v0    # "first$iv":Ljava/util/ArrayList;
    .local v1, "second$iv":Ljava/util/ArrayList;
    .local v19, "$this$partition$iv":Ljava/lang/Iterable;
    new-instance v7, Lkotlin/Pair;

    invoke-direct {v7, v0, v1}, Lkotlin/Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 56
    .end local v0    # "first$iv":Ljava/util/ArrayList;
    .end local v1    # "second$iv":Ljava/util/ArrayList;
    .end local v13    # "$i$f$partition":I
    .end local v19    # "$this$partition$iv":Ljava/lang/Iterable;
    invoke-virtual {v7}, Lkotlin/Pair;->component1()Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/util/List;

    .local v0, "even":Ljava/util/List;
    invoke-virtual {v7}, Lkotlin/Pair;->component2()Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/util/List;

    .line 57
    .local v1, "odd":Ljava/util/List;
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v7

    add-int v7, v17, v7

    invoke-interface {v1}, Ljava/util/List;->size()I

    move-result v13

    sub-int/2addr v7, v13

    return v7
.end method

.method public static final factories()I
    .registers 18

    .line 7
    const/4 v0, 0x3

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    const/4 v2, 0x1

    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    const/4 v4, 0x2

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    filled-new-array {v1, v3, v5}, [Ljava/lang/Integer;

    move-result-object v6

    invoke-static {v6}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v6

    .line 8
    .local v6, "list":Ljava/util/List;
    invoke-static {}, Lkotlin/collections/CollectionsKt;->emptyList()Ljava/util/List;

    move-result-object v7

    .line 9
    .local v7, "empty":Ljava/util/List;
    const-string v8, "b"

    const-string v9, "a"

    filled-new-array {v9, v8}, [Ljava/lang/String;

    move-result-object v8

    invoke-static {v8}, Lkotlin/collections/CollectionsKt;->mutableListOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v8

    .line 10
    .local v8, "mutable":Ljava/util/List;
    filled-new-array {v3, v5, v5, v1}, [Ljava/lang/Integer;

    move-result-object v1

    invoke-static {v1}, Lkotlin/collections/SetsKt;->setOf([Ljava/lang/Object;)Ljava/util/Set;

    move-result-object v1

    .line 11
    .local v1, "set":Ljava/util/Set;
    new-array v10, v4, [Lkotlin/Pair;

    const-string v11, "one"

    invoke-static {v11, v3}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v11

    const/4 v12, 0x0

    aput-object v11, v10, v12

    const-string v11, "two"

    invoke-static {v11, v5}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v11

    aput-object v11, v10, v2

    invoke-static {v10}, Lkotlin/collections/MapsKt;->mapOf([Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v10

    .line 12
    .local v10, "map":Ljava/util/Map;
    new-instance v11, Ljava/util/LinkedHashMap;

    invoke-direct {v11}, Ljava/util/LinkedHashMap;-><init>()V

    check-cast v11, Ljava/util/Map;

    .line 13
    .local v11, "mutableMap":Ljava/util/Map;
    const-string v13, "x"

    const-string v14, "y"

    filled-new-array {v13, v14}, [Ljava/lang/String;

    move-result-object v13

    .line 14
    .local v13, "array":[Ljava/lang/String;
    filled-new-array {v2, v4, v0}, [I

    move-result-object v0

    .line 15
    .local v0, "ints":[I
    new-array v4, v4, [J

    fill-array-data v4, :array_0

    .line 16
    .local v4, "longs":[J
    new-array v2, v2, [Lkotlin/Pair;

    invoke-static {v3, v9}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v9

    aput-object v9, v2, v12

    invoke-static {v2}, Lkotlin/collections/MapsKt;->hashMapOf([Lkotlin/Pair;)Ljava/util/HashMap;

    move-result-object v2

    .line 17
    .local v2, "hash":Ljava/util/HashMap;
    filled-new-array {v3, v5}, [Ljava/lang/Integer;

    move-result-object v9

    invoke-static {v9}, Lkotlin/collections/SetsKt;->linkedSetOf([Ljava/lang/Object;)Ljava/util/LinkedHashSet;

    move-result-object v9

    .line 18
    .local v9, "linked":Ljava/util/LinkedHashSet;
    filled-new-array {v3}, [Ljava/lang/Integer;

    move-result-object v12

    invoke-static {v12}, Lkotlin/collections/CollectionsKt;->arrayListOf([Ljava/lang/Object;)Ljava/util/ArrayList;

    move-result-object v12

    .line 19
    .local v12, "arrayList":Ljava/util/ArrayList;
    const-string v14, "c"

    invoke-interface {v8, v14}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 20
    move-object v14, v8

    check-cast v14, Ljava/util/Collection;

    const-string v15, "d"

    invoke-interface {v14, v15}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    .line 21
    const-string v14, "k"

    invoke-interface {v11, v14, v3}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 22
    const-string v3, "j"

    .local v3, "key$iv":Ljava/lang/Object;
    move-object v14, v11

    .local v14, "$this$getOrPut$iv":Ljava/util/Map;
    const/4 v15, 0x0

    .line 124
    .local v15, "$i$f$getOrPut":I
    invoke-interface {v14, v3}, Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v16

    .line 125
    .local v16, "value$iv":Ljava/lang/Object;
    if-nez v16, :cond_0

    .line 126
    const/16 v17, 0x0

    .line 22
    .local v17, "$i$a$-getOrPut-CollectionsKt$factories$1":I
    nop

    .line 126
    .end local v17    # "$i$a$-getOrPut-CollectionsKt$factories$1":I
    nop

    .line 127
    .local v5, "answer$iv":Ljava/lang/Object;
    invoke-interface {v14, v3, v5}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 128
    nop

    .end local v5    # "answer$iv":Ljava/lang/Object;
    goto :goto_0

    .line 130
    :cond_0
    nop

    .line 125
    :goto_0
    nop

    .line 23
    .end local v3    # "key$iv":Ljava/lang/Object;
    .end local v14    # "$this$getOrPut$iv":Ljava/util/Map;
    .end local v15    # "$i$f$getOrPut":I
    .end local v16    # "value$iv":Ljava/lang/Object;
    invoke-interface {v6}, Ljava/util/List;->size()I

    move-result v3

    invoke-interface {v7}, Ljava/util/List;->size()I

    move-result v5

    add-int/2addr v3, v5

    invoke-interface {v8}, Ljava/util/List;->size()I

    move-result v5

    add-int/2addr v3, v5

    invoke-interface {v1}, Ljava/util/Set;->size()I

    move-result v5

    add-int/2addr v3, v5

    invoke-interface {v10}, Ljava/util/Map;->size()I

    move-result v5

    add-int/2addr v3, v5

    invoke-interface {v11}, Ljava/util/Map;->size()I

    move-result v5

    add-int/2addr v3, v5

    array-length v5, v13

    add-int/2addr v3, v5

    array-length v5, v0

    add-int/2addr v3, v5

    .line 24
    array-length v5, v4

    .line 23
    add-int/2addr v3, v5

    .line 24
    invoke-virtual {v2}, Ljava/util/HashMap;->size()I

    move-result v5

    .line 23
    add-int/2addr v3, v5

    .line 24
    invoke-virtual {v9}, Ljava/util/LinkedHashSet;->size()I

    move-result v5

    .line 23
    add-int/2addr v3, v5

    .line 24
    invoke-virtual {v12}, Ljava/util/ArrayList;->size()I

    move-result v5

    .line 23
    add-int/2addr v3, v5

    return v3

    :array_0
    .array-data 8
        0x1
        0x2
    .end array-data
.end method

.method public static final main()V
    .registers 2

    .line 121
    invoke-static {}, Lfx/kotlin/collections/CollectionsKt;->useAll()Ljava/lang/String;

    move-result-object v0

    sget-object v1, Ljava/lang/System;->out:Ljava/io/PrintStream;

    invoke-virtual {v1, v0}, Ljava/io/PrintStream;->println(Ljava/lang/Object;)V

    .line 122
    return-void
.end method

.method public static synthetic main([Ljava/lang/String;)V
    .registers 1

    invoke-static {}, Lfx/kotlin/collections/CollectionsKt;->main()V

    return-void
.end method

.method public static final mutation()I
    .registers 9

    .line 85
    const/4 v0, 0x5

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    const/4 v1, 0x3

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    const/4 v3, 0x1

    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    filled-new-array {v0, v2, v4}, [Ljava/lang/Integer;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->mutableListOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    .line 86
    .local v0, "list":Ljava/util/List;
    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->sort(Ljava/util/List;)V

    .line 87
    const/4 v5, 0x0

    invoke-interface {v0, v5}, Ljava/util/List;->remove(I)Ljava/lang/Object;

    .line 88
    const/16 v6, 0x9

    invoke-static {v6}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v6

    invoke-interface {v0, v5, v6}, Ljava/util/List;->add(ILjava/lang/Object;)V

    .line 89
    invoke-interface {v0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v6

    .line 90
    .local v6, "it":Ljava/util/Iterator;
    const/4 v7, 0x0

    .line 91
    .local v7, "acc":I
    :goto_0
    invoke-interface {v6}, Ljava/util/Iterator;->hasNext()Z

    move-result v8

    if-eqz v8, :cond_1

    .line 92
    invoke-interface {v6}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v8

    check-cast v8, Ljava/lang/Number;

    invoke-virtual {v8}, Ljava/lang/Number;->intValue()I

    move-result v8

    .line 93
    .local v8, "v":I
    if-ne v8, v1, :cond_0

    invoke-interface {v6}, Ljava/util/Iterator;->remove()V

    goto :goto_0

    :cond_0
    add-int/2addr v7, v8

    .end local v8    # "v":I
    goto :goto_0

    .line 95
    :cond_1
    new-array v1, v3, [Lkotlin/Pair;

    const-string v3, "a"

    invoke-static {v3, v4}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v8

    aput-object v8, v1, v5

    invoke-static {v1}, Lkotlin/collections/MapsKt;->mutableMapOf([Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v1

    .line 96
    .local v1, "map":Ljava/util/Map;
    invoke-interface {v1, v3}, Ljava/util/Map;->remove(Ljava/lang/Object;)Ljava/lang/Object;

    .line 97
    const-string v3, "b"

    const/4 v5, 0x2

    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v8

    invoke-static {v3, v8}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v3

    invoke-static {v3}, Lkotlin/collections/MapsKt;->mapOf(Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v3

    invoke-interface {v1, v3}, Ljava/util/Map;->putAll(Ljava/util/Map;)V

    .line 98
    filled-new-array {v4}, [Ljava/lang/Integer;

    move-result-object v3

    invoke-static {v3}, Lkotlin/collections/SetsKt;->mutableSetOf([Ljava/lang/Object;)Ljava/util/Set;

    move-result-object v3

    .line 99
    .local v3, "set":Ljava/util/Set;
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    filled-new-array {v4, v2}, [Ljava/lang/Integer;

    move-result-object v2

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v2

    check-cast v2, Ljava/util/Collection;

    invoke-interface {v3, v2}, Ljava/util/Set;->addAll(Ljava/util/Collection;)Z

    .line 100
    invoke-static {v5}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    invoke-static {v2}, Lkotlin/collections/SetsKt;->setOf(Ljava/lang/Object;)Ljava/util/Set;

    move-result-object v2

    check-cast v2, Ljava/util/Collection;

    invoke-interface {v3, v2}, Ljava/util/Set;->retainAll(Ljava/util/Collection;)Z

    .line 101
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v2

    add-int/2addr v2, v7

    invoke-interface {v1}, Ljava/util/Map;->size()I

    move-result v4

    add-int/2addr v2, v4

    invoke-interface {v3}, Ljava/util/Set;->size()I

    move-result v4

    add-int/2addr v2, v4

    return v2
.end method

.method public static final nulls(Ljava/util/List;Ljava/util/Map;)I
    .registers 9
    .param p0, "xs"    # Ljava/util/List;
    .param p1, "m"    # Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/lang/Integer;",
            ">;)I"
        }
    .end annotation

    const-string v0, "xs"

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    const-string v0, "m"

    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V

    .line 106
    move-object v0, p0

    check-cast v0, Ljava/lang/Iterable;

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->filterNotNull(Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v0

    .line 107
    .local v0, "notNull":Ljava/util/List;
    invoke-static {p0}, Lkotlin/collections/CollectionsKt;->firstOrNull(Ljava/util/List;)Ljava/lang/Object;

    move-result-object v1

    check-cast v1, Ljava/lang/Integer;

    const/4 v2, 0x0

    if-eqz v1, :cond_0

    invoke-virtual {v1}, Ljava/lang/Integer;->intValue()I

    move-result v1

    goto :goto_0

    :cond_0
    move v1, v2

    .line 108
    .local v1, "first":I
    :goto_0
    const-string v3, "missing"

    invoke-interface {p1, v3}, Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Integer;

    const/4 v4, 0x1

    if-eqz v3, :cond_1

    invoke-virtual {v3}, Ljava/lang/Integer;->intValue()I

    move-result v3

    goto :goto_1

    :cond_1
    const-string v3, "x"

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    invoke-interface {p1, v3, v5}, Ljava/util/Map;->getOrDefault(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Number;

    invoke-virtual {v3}, Ljava/lang/Number;->intValue()I

    move-result v3

    .line 109
    .local v3, "get":I
    :goto_1
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v5

    const/4 v6, 0x5

    if-ge v6, v5, :cond_2

    goto :goto_2

    :cond_2
    move v4, v2

    :goto_2
    if-eqz v4, :cond_3

    invoke-interface {v0, v6}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v4

    goto :goto_3

    .line 153
    .local v6, "it":I
    :cond_3
    const/4 v4, 0x0

    .line 109
    .local v4, "$i$a$-getOrElse-CollectionsKt$nulls$idx$1":I
    const/4 v4, -0x1

    .end local v4    # "$i$a$-getOrElse-CollectionsKt$nulls$idx$1":I
    .end local v6    # "it":I
    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    :goto_3
    check-cast v4, Ljava/lang/Number;

    invoke-virtual {v4}, Ljava/lang/Number;->intValue()I

    move-result v4

    .line 110
    .local v4, "idx":I
    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->lastOrNull(Ljava/util/List;)Ljava/lang/Object;

    move-result-object v5

    check-cast v5, Ljava/lang/Integer;

    if-eqz v5, :cond_4

    check-cast v5, Ljava/lang/Number;

    invoke-virtual {v5}, Ljava/lang/Number;->intValue()I

    move-result v2

    .line 153
    .local v2, "it":I
    const/4 v5, 0x0

    .line 110
    .local v5, "$i$a$-let-CollectionsKt$nulls$last$1":I
    mul-int/lit8 v2, v2, 0x2

    .line 111
    .end local v5    # "$i$a$-let-CollectionsKt$nulls$last$1":I
    .local v2, "last":I
    :cond_4
    invoke-interface {v0}, Ljava/util/List;->size()I

    move-result v5

    add-int/2addr v5, v1

    add-int/2addr v5, v3

    add-int/2addr v5, v4

    add-int/2addr v5, v2

    const/4 v6, 0x0

    invoke-interface {p0, v6}, Ljava/util/List;->indexOf(Ljava/lang/Object;)I

    move-result v6

    add-int/2addr v5, v6

    return v5
.end method

.method public static final pairs()Ljava/lang/String;
    .registers 20

    .line 62
    new-instance v0, Lkotlin/Pair;

    const/4 v1, 0x1

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v2

    const-string v3, "x"

    invoke-direct {v0, v3, v2}, Lkotlin/Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    .line 63
    .local v0, "p":Lkotlin/Pair;
    const/4 v3, 0x2

    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v3

    const/4 v4, 0x0

    invoke-static {v0, v4, v3, v1, v4}, Lkotlin/Pair;->copy$default(Lkotlin/Pair;Ljava/lang/Object;Ljava/lang/Object;ILjava/lang/Object;)Lkotlin/Pair;

    move-result-object v1

    .line 64
    .local v1, "q":Lkotlin/Pair;
    new-instance v4, Lkotlin/Triple;

    invoke-virtual {v0}, Lkotlin/Pair;->getFirst()Ljava/lang/Object;

    move-result-object v5

    invoke-virtual {v1}, Lkotlin/Pair;->getSecond()Ljava/lang/Object;

    move-result-object v6

    const-wide/16 v7, 0x3

    invoke-static {v7, v8}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;

    move-result-object v7

    invoke-direct {v4, v5, v6, v7}, Lkotlin/Triple;-><init>(Ljava/lang/Object;Ljava/lang/Object;Ljava/lang/Object;)V

    .line 65
    .local v4, "t":Lkotlin/Triple;
    invoke-virtual {v4}, Lkotlin/Triple;->getSecond()Ljava/lang/Object;

    move-result-object v5

    invoke-virtual {v4}, Lkotlin/Triple;->getFirst()Ljava/lang/Object;

    move-result-object v6

    invoke-static {v5, v6}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v5

    .line 66
    .local v5, "swapped":Lkotlin/Pair;
    invoke-static {v0}, Lkotlin/TuplesKt;->toList(Lkotlin/Pair;)Ljava/util/List;

    move-result-object v6

    check-cast v6, Ljava/util/Collection;

    invoke-static {v4}, Lkotlin/TuplesKt;->toList(Lkotlin/Triple;)Ljava/util/List;

    move-result-object v7

    check-cast v7, Ljava/lang/Iterable;

    invoke-static {v6, v7}, Lkotlin/collections/CollectionsKt;->plus(Ljava/util/Collection;Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v6

    .line 67
    .local v6, "list":Ljava/util/List;
    filled-new-array {v2, v3}, [Ljava/lang/Integer;

    move-result-object v2

    invoke-static {v2}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v2

    check-cast v2, Ljava/lang/Iterable;

    const-string v3, "b"

    const-string v7, "a"

    filled-new-array {v7, v3}, [Ljava/lang/String;

    move-result-object v3

    invoke-static {v3}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v3

    check-cast v3, Ljava/lang/Iterable;

    invoke-static {v2, v3}, Lkotlin/collections/CollectionsKt;->zip(Ljava/lang/Iterable;Ljava/lang/Iterable;)Ljava/util/List;

    move-result-object v2

    .line 68
    .local v2, "zipped":Ljava/util/List;
    move-object v3, v2

    check-cast v3, Ljava/lang/Iterable;

    invoke-static {v3}, Lkotlin/collections/CollectionsKt;->unzip(Ljava/lang/Iterable;)Lkotlin/Pair;

    move-result-object v3

    .line 69
    .local v3, "unzipped":Lkotlin/Pair;
    const-string v8, "bb"

    filled-new-array {v7, v8}, [Ljava/lang/String;

    move-result-object v7

    invoke-static {v7}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v7

    check-cast v7, Ljava/lang/Iterable;

    .local v7, "$this$associate$iv":Ljava/lang/Iterable;
    const/4 v8, 0x0

    .line 203
    .local v8, "$i$f$associate":I
    const/16 v9, 0xa

    invoke-static {v7, v9}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v10

    invoke-static {v10}, Lkotlin/collections/MapsKt;->mapCapacity(I)I

    move-result v10

    const/16 v11, 0x10

    invoke-static {v10, v11}, Lkotlin/ranges/RangesKt;->coerceAtLeast(II)I

    move-result v10

    .line 204
    .local v10, "capacity$iv":I
    new-instance v11, Ljava/util/LinkedHashMap;

    invoke-direct {v11, v10}, Ljava/util/LinkedHashMap;-><init>(I)V

    check-cast v11, Ljava/util/Map;

    .local v11, "destination$iv$iv":Ljava/util/Map;
    move-object v12, v7

    .local v12, "$this$associateTo$iv$iv":Ljava/lang/Iterable;
    const/4 v13, 0x0

    .line 205
    .local v13, "$i$f$associateTo":I
    invoke-interface {v12}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v14

    :goto_0
    invoke-interface {v14}, Ljava/util/Iterator;->hasNext()Z

    move-result v15

    if-eqz v15, :cond_0

    invoke-interface {v14}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v15

    .line 206
    .local v15, "element$iv$iv":Ljava/lang/Object;
    move-object v9, v15

    check-cast v9, Ljava/lang/String;

    .local v9, "it":Ljava/lang/String;
    const/16 v17, 0x0

    .line 69
    .local v17, "$i$a$-associate-CollectionsKt$pairs$assoc$1":I
    invoke-virtual {v9}, Ljava/lang/String;->length()I

    move-result v18

    move-object/from16 v19, v7

    .end local v7    # "$this$associate$iv":Ljava/lang/Iterable;
    .local v19, "$this$associate$iv":Ljava/lang/Iterable;
    invoke-static/range {v18 .. v18}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v7

    invoke-static {v9, v7}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v7

    .line 206
    .end local v9    # "it":Ljava/lang/String;
    .end local v17    # "$i$a$-associate-CollectionsKt$pairs$assoc$1":I
    invoke-virtual {v7}, Lkotlin/Pair;->getFirst()Ljava/lang/Object;

    move-result-object v9

    invoke-virtual {v7}, Lkotlin/Pair;->getSecond()Ljava/lang/Object;

    move-result-object v7

    invoke-interface {v11, v9, v7}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    move-object/from16 v7, v19

    const/16 v9, 0xa

    goto :goto_0

    .line 208
    .end local v15    # "element$iv$iv":Ljava/lang/Object;
    .end local v19    # "$this$associate$iv":Ljava/lang/Iterable;
    .restart local v7    # "$this$associate$iv":Ljava/lang/Iterable;
    :cond_0
    move-object/from16 v19, v7

    .line 204
    .end local v7    # "$this$associate$iv":Ljava/lang/Iterable;
    .end local v11    # "destination$iv$iv":Ljava/util/Map;
    .end local v12    # "$this$associateTo$iv$iv":Ljava/lang/Iterable;
    .end local v13    # "$i$f$associateTo":I
    .restart local v19    # "$this$associate$iv":Ljava/lang/Iterable;
    nop

    .line 69
    .end local v8    # "$i$f$associate":I
    .end local v10    # "capacity$iv":I
    .end local v19    # "$this$associate$iv":Ljava/lang/Iterable;
    nop

    .line 70
    .local v11, "assoc":Ljava/util/Map;
    const-string v7, "q"

    invoke-static {v7}, Lkotlin/collections/CollectionsKt;->listOf(Ljava/lang/Object;)Ljava/util/List;

    move-result-object v7

    check-cast v7, Ljava/lang/Iterable;

    .local v7, "$this$mapIndexed$iv":Ljava/lang/Iterable;
    const/4 v8, 0x0

    .line 209
    .local v8, "$i$f$mapIndexed":I
    new-instance v9, Ljava/util/ArrayList;

    const/16 v10, 0xa

    invoke-static {v7, v10}, Lkotlin/collections/CollectionsKt;->collectionSizeOrDefault(Ljava/lang/Iterable;I)I

    move-result v10

    invoke-direct {v9, v10}, Ljava/util/ArrayList;-><init>(I)V

    check-cast v9, Ljava/util/Collection;

    .local v9, "destination$iv$iv":Ljava/util/Collection;
    move-object v10, v7

    .local v10, "$this$mapIndexedTo$iv$iv":Ljava/lang/Iterable;
    const/4 v12, 0x0

    .line 210
    .local v12, "$i$f$mapIndexedTo":I
    const/4 v13, 0x0

    .line 211
    .local v13, "index$iv$iv":I
    invoke-interface {v10}, Ljava/lang/Iterable;->iterator()Ljava/util/Iterator;

    move-result-object v14

    :goto_1
    invoke-interface {v14}, Ljava/util/Iterator;->hasNext()Z

    move-result v15

    if-eqz v15, :cond_2

    invoke-interface {v14}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v15

    .line 212
    .local v15, "item$iv$iv":Ljava/lang/Object;
    add-int/lit8 v16, v13, 0x1

    .end local v13    # "index$iv$iv":I
    .local v16, "index$iv$iv":I
    if-gez v13, :cond_1

    invoke-static {}, Lkotlin/collections/CollectionsKt;->throwIndexOverflow()V

    :cond_1
    move-object/from16 v17, v7

    .end local v7    # "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .local v17, "$this$mapIndexed$iv":Ljava/lang/Iterable;
    move-object v7, v15

    check-cast v7, Ljava/lang/String;

    .local v7, "s":Ljava/lang/String;
    .local v13, "i":I
    const/16 v18, 0x0

    .line 70
    .local v18, "$i$a$-mapIndexed-CollectionsKt$pairs$withIdx$1":I
    move/from16 v19, v8

    .end local v8    # "$i$f$mapIndexed":I
    .local v19, "$i$f$mapIndexed":I
    invoke-static {v13}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v8

    invoke-static {v8, v7}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v7

    .line 212
    .end local v7    # "s":Ljava/lang/String;
    .end local v13    # "i":I
    .end local v18    # "$i$a$-mapIndexed-CollectionsKt$pairs$withIdx$1":I
    invoke-interface {v9, v7}, Ljava/util/Collection;->add(Ljava/lang/Object;)Z

    move/from16 v13, v16

    move-object/from16 v7, v17

    move/from16 v8, v19

    goto :goto_1

    .line 213
    .end local v15    # "item$iv$iv":Ljava/lang/Object;
    .end local v16    # "index$iv$iv":I
    .end local v17    # "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .end local v19    # "$i$f$mapIndexed":I
    .local v7, "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .restart local v8    # "$i$f$mapIndexed":I
    .local v13, "index$iv$iv":I
    :cond_2
    move-object/from16 v17, v7

    move/from16 v19, v8

    .end local v7    # "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .end local v8    # "$i$f$mapIndexed":I
    .end local v9    # "destination$iv$iv":Ljava/util/Collection;
    .end local v10    # "$this$mapIndexedTo$iv$iv":Ljava/lang/Iterable;
    .end local v12    # "$i$f$mapIndexedTo":I
    .end local v13    # "index$iv$iv":I
    .restart local v17    # "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .restart local v19    # "$i$f$mapIndexed":I
    move-object v7, v9

    check-cast v7, Ljava/util/List;

    .line 209
    nop

    .line 70
    .end local v17    # "$this$mapIndexed$iv":Ljava/lang/Iterable;
    .end local v19    # "$i$f$mapIndexed":I
    nop

    .line 71
    .local v7, "withIdx":Ljava/util/List;
    new-instance v8, Ljava/lang/StringBuilder;

    invoke-direct {v8}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v8, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v11}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8, v7}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v8

    invoke-virtual {v8}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v8

    return-object v8
.end method

.method public static final sequences(I)I
    .registers 10
    .param p0, "n"    # I

    .line 76
    const/4 v0, 0x0

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    new-instance v1, Lfx/kotlin/collections/CollectionsKt$0;

    invoke-direct {v1}, Lfx/kotlin/collections/CollectionsKt$0;-><init>()V

    invoke-static {v0, v1}, Lkotlin/sequences/SequencesKt;->generateSequence(Ljava/lang/Object;Lkotlin/jvm/functions/Function1;)Lkotlin/sequences/Sequence;

    move-result-object v0

    invoke-static {v0, p0}, Lkotlin/sequences/SequencesKt;->take(Lkotlin/sequences/Sequence;I)Lkotlin/sequences/Sequence;

    move-result-object v0

    invoke-static {v0}, Lkotlin/sequences/SequencesKt;->toList(Lkotlin/sequences/Sequence;)Ljava/util/List;

    move-result-object v0

    .line 77
    .local v0, "evens":Ljava/util/List;
    new-instance v1, Lkotlin/ranges/IntRange;

    const/4 v2, 0x1

    invoke-direct {v1, v2, p0}, Lkotlin/ranges/IntRange;-><init>(II)V

    move-object v3, v1

    check-cast v3, Ljava/lang/Iterable;

    const/4 v7, 0x4

    const/4 v8, 0x0

    const/4 v4, 0x2

    const/4 v5, 0x1

    const/4 v6, 0x0

    invoke-static/range {v3 .. v8}, Lkotlin/collections/CollectionsKt;->windowed$default(Ljava/lang/Iterable;IIZILjava/lang/Object;)Ljava/util/List;

    move-result-object v1

    invoke-interface {v1}, Ljava/util/List;->size()I

    move-result v1

    .line 78
    .local v1, "windows":I
    new-instance v3, Lkotlin/ranges/IntRange;

    invoke-direct {v3, v2, p0}, Lkotlin/ranges/IntRange;-><init>(II)V

    check-cast v3, Ljava/lang/Iterable;

    const/4 v4, 0x3

    invoke-static {v3, v4}, Lkotlin/collections/CollectionsKt;->chunked(Ljava/lang/Iterable;I)Ljava/util/List;

    move-result-object v3

    invoke-interface {v3}, Ljava/util/List;->size()I

    move-result v3

    .line 79
    .local v3, "chunks":I
    new-instance v4, Lkotlin/ranges/IntRange;

    invoke-direct {v4, v2, p0}, Lkotlin/ranges/IntRange;-><init>(II)V

    check-cast v4, Ljava/lang/Iterable;

    invoke-static {v4}, Lkotlin/collections/CollectionsKt;->asSequence(Ljava/lang/Iterable;)Lkotlin/sequences/Sequence;

    move-result-object v2

    new-instance v4, Lfx/kotlin/collections/CollectionsKt$1;

    invoke-direct {v4}, Lfx/kotlin/collections/CollectionsKt$1;-><init>()V

    invoke-static {v2, v4}, Lkotlin/sequences/SequencesKt;->map(Lkotlin/sequences/Sequence;Lkotlin/jvm/functions/Function1;)Lkotlin/sequences/Sequence;

    move-result-object v2

    new-instance v4, Lfx/kotlin/collections/CollectionsKt$2;

    invoke-direct {v4}, Lfx/kotlin/collections/CollectionsKt$2;-><init>()V

    invoke-static {v2, v4}, Lkotlin/sequences/SequencesKt;->filter(Lkotlin/sequences/Sequence;Lkotlin/jvm/functions/Function1;)Lkotlin/sequences/Sequence;

    move-result-object v2

    invoke-static {v2}, Lkotlin/sequences/SequencesKt;->sumOfInt(Lkotlin/sequences/Sequence;)I

    move-result v2

    .line 80
    .local v2, "lazy":I
    move-object v4, v0

    check-cast v4, Ljava/lang/Iterable;

    invoke-static {v4}, Lkotlin/collections/CollectionsKt;->sumOfInt(Ljava/lang/Iterable;)I

    move-result v4

    add-int/2addr v4, v1

    add-int/2addr v4, v3

    add-int/2addr v4, v2

    return v4
.end method

.method static final sequences$lambda$0(I)Ljava/lang/Integer;
    .registers 2
    .param p0, "it"    # I

    .line 76
    add-int/lit8 v0, p0, 0x2

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    return-object v0
.end method

.method static final sequences$lambda$1(I)I
    .registers 2
    .param p0, "it"    # I

    .line 79
    mul-int v0, p0, p0

    return v0
.end method

.method static final sequences$lambda$2(I)Z
    .registers 3
    .param p0, "it"    # I

    .line 79
    rem-int/lit8 v0, p0, 0x2

    const/4 v1, 0x1

    if-ne v0, v1, :cond_0

    goto :goto_0

    :cond_0
    const/4 v1, 0x0

    :goto_0
    return v1
.end method

.method public static final useAll()Ljava/lang/String;
    .registers 10

    .line 115
    const/4 v0, 0x2

    new-array v1, v0, [Lfx/kotlin/collections/Person;

    new-instance v2, Lfx/kotlin/collections/Person;

    const/16 v3, 0x1e

    const-string v4, "Oslo"

    const-string v5, "Ann"

    invoke-direct {v2, v5, v3, v4}, Lfx/kotlin/collections/Person;-><init>(Ljava/lang/String;ILjava/lang/String;)V

    const/4 v3, 0x0

    aput-object v2, v1, v3

    new-instance v2, Lfx/kotlin/collections/Person;

    const/16 v3, 0x11

    const-string v4, "Rome"

    const-string v5, "Bob"

    invoke-direct {v2, v5, v3, v4}, Lfx/kotlin/collections/Person;-><init>(Ljava/lang/String;ILjava/lang/String;)V

    const/4 v3, 0x1

    .line 116
    invoke-static {v3}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v4

    .line 115
    aput-object v2, v1, v3

    invoke-static {v1}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v1

    .line 116
    .local v1, "people":Ljava/util/List;
    invoke-static {}, Lfx/kotlin/collections/CollectionsKt;->factories()I

    move-result v2

    invoke-static {v1}, Lfx/kotlin/collections/CollectionsKt;->chains(Ljava/util/List;)Ljava/lang/String;

    move-result-object v3

    const-string v5, "k"

    invoke-static {v5, v4}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v5

    invoke-static {v5}, Lkotlin/collections/MapsKt;->mapOf(Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v5

    invoke-static {v1, v5}, Lfx/kotlin/collections/CollectionsKt;->destructuring(Ljava/util/List;Ljava/util/Map;)I

    move-result v5

    invoke-static {}, Lfx/kotlin/collections/CollectionsKt;->pairs()Ljava/lang/String;

    move-result-object v6

    const/4 v7, 0x5

    invoke-static {v7}, Lfx/kotlin/collections/CollectionsKt;->sequences(I)I

    move-result v7

    .line 117
    invoke-static {}, Lfx/kotlin/collections/CollectionsKt;->mutation()I

    move-result v8

    const/4 v9, 0x0

    filled-new-array {v4, v9}, [Ljava/lang/Integer;

    move-result-object v4

    invoke-static {v4}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v4

    const-string v9, "x"

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    invoke-static {v9, v0}, Lkotlin/TuplesKt;->to(Ljava/lang/Object;Ljava/lang/Object;)Lkotlin/Pair;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/MapsKt;->mapOf(Lkotlin/Pair;)Ljava/util/Map;

    move-result-object v0

    invoke-static {v4, v0}, Lfx/kotlin/collections/CollectionsKt;->nulls(Ljava/util/List;Ljava/util/Map;)I

    move-result v0

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v4, v2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v6}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 116
    return-object v0
.end method
