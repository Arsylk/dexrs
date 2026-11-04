.class public Lfx/java/generics/Generics;
.super Ljava/lang/Object;
.source "Generics.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/generics/Generics$Box;,
        Lfx/java/generics/Generics$Pair;,
        Lfx/java/generics/Generics$Leaf;,
        Lfx/java/generics/Generics$Node;,
        Lfx/java/generics/Generics$Visitor;
    }
.end annotation


# instance fields
.field public boxes:[Lfx/java/generics/Generics$Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "[",
            "Lfx/java/generics/Generics$Box<",
            "*>;"
        }
    .end annotation
.end field

.field public lower:Lfx/java/generics/Generics$Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/java/generics/Generics$Box<",
            "-",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation
.end field

.field public names:Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
.end field

.field public nested:Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "[I>;>;"
        }
    .end annotation
.end field

.field public table:Ljava/util/Map;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/Map<",
            "Ljava/lang/String;",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;>;"
        }
    .end annotation
.end field

.field public upper:Lfx/java/generics/Generics$Box;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Lfx/java/generics/Generics$Box<",
            "+",
            "Ljava/lang/Number;",
            ">;"
        }
    .end annotation
.end field


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 78
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    iput-object v0, p0, Lfx/java/generics/Generics;->names:Ljava/util/List;

    .line 79
    new-instance v0, Ljava/util/HashMap;

    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V

    iput-object v0, p0, Lfx/java/generics/Generics;->table:Ljava/util/Map;

    return-void
.end method

.method public static clamp(Ljava/lang/Number;Ljava/lang/Number;Ljava/lang/Number;)Ljava/lang/Number;
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "v",
            "lo",
            "hi"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Number;",
            ":",
            "Ljava/lang/Comparable<",
            "TT;>;>(TT;TT;TT;)TT;"
        }
    .end annotation

    .line 130
    .local p0, "v":Ljava/lang/Number;, "TT;"
    .local p1, "lo":Ljava/lang/Number;, "TT;"
    .local p2, "hi":Ljava/lang/Number;, "TT;"
    move-object v0, p0

    check-cast v0, Ljava/lang/Comparable;

    invoke-interface {v0, p1}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v0

    if-gez v0, :cond_0

    .line 131
    return-object p1

    .line 133
    :cond_0
    move-object v0, p0

    check-cast v0, Ljava/lang/Comparable;

    invoke-interface {v0, p2}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v0

    if-lez v0, :cond_1

    .line 134
    return-object p2

    .line 136
    :cond_1
    return-object p0
.end method

.method public static fill(Ljava/util/List;I)V
    .registers 4
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "xs",
            "n"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "-",
            "Ljava/lang/Integer;",
            ">;I)V"
        }
    .end annotation

    .line 107
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<-Ljava/lang/Integer;>;"
    const/4 v0, 0x0

    .local v0, "i":I
    :goto_0
    if-ge v0, p1, :cond_0

    .line 108
    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    invoke-interface {p0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 107
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 110
    .end local v0    # "i":I
    :cond_0
    return-void
.end method

.method public static index(Ljava/util/List;)Ljava/util/Map;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "lists"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<K:",
            "Ljava/lang/Object;",
            "V::",
            "Ljava/util/List<",
            "TK;>;>(",
            "Ljava/util/List<",
            "TV;>;)",
            "Ljava/util/Map<",
            "TK;TV;>;"
        }
    .end annotation

    .line 119
    .local p0, "lists":Ljava/util/List;, "Ljava/util/List<TV;>;"
    new-instance v0, Ljava/util/HashMap;

    invoke-direct {v0}, Ljava/util/HashMap;-><init>()V

    .line 120
    .local v0, "m":Ljava/util/Map;, "Ljava/util/Map<TK;TV;>;"
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_1

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/util/List;

    .line 121
    .local v2, "v":Ljava/util/List;, "TV;"
    invoke-interface {v2}, Ljava/util/List;->isEmpty()Z

    move-result v3

    if-nez v3, :cond_0

    .line 122
    const/4 v3, 0x0

    invoke-interface {v2, v3}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v3

    invoke-interface {v0, v3, v2}, Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;

    .line 124
    .end local v2    # "v":Ljava/util/List;, "TV;"
    :cond_0
    goto :goto_0

    .line 125
    :cond_1
    return-object v0
.end method

.method public static varargs listOf([Ljava/lang/Object;)Ljava/util/List;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">([TT;)",
            "Ljava/util/List<",
            "TT;>;"
        }
    .end annotation

    .annotation runtime Ljava/lang/SafeVarargs;
    .end annotation

    .line 159
    .local p0, "xs":[Ljava/lang/Object;, "[TT;"
    new-instance v0, Ljava/util/ArrayList;

    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V

    .line 160
    .local v0, "out":Ljava/util/List;, "Ljava/util/List<TT;>;"
    array-length v1, p0

    const/4 v2, 0x0

    :goto_0
    if-ge v2, v1, :cond_0

    aget-object v3, p0, v2

    .line 161
    .local v3, "x":Ljava/lang/Object;, "TT;"
    invoke-interface {v0, v3}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 160
    .end local v3    # "x":Ljava/lang/Object;, "TT;"
    add-int/lit8 v2, v2, 0x1

    goto :goto_0

    .line 163
    :cond_0
    return-object v0
.end method

.method public static max(Ljava/util/List;)Ljava/lang/Comparable;
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T::",
            "Ljava/lang/Comparable<",
            "TT;>;>(",
            "Ljava/util/List<",
            "TT;>;)TT;"
        }
    .end annotation

    .line 87
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<TT;>;"
    const/4 v0, 0x0

    invoke-interface {p0, v0}, Ljava/util/List;->get(I)Ljava/lang/Object;

    move-result-object v0

    check-cast v0, Ljava/lang/Comparable;

    .line 88
    .local v0, "best":Ljava/lang/Comparable;, "TT;"
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v1

    :goto_0
    invoke-interface {v1}, Ljava/util/Iterator;->hasNext()Z

    move-result v2

    if-eqz v2, :cond_1

    invoke-interface {v1}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v2

    check-cast v2, Ljava/lang/Comparable;

    .line 89
    .local v2, "x":Ljava/lang/Comparable;, "TT;"
    invoke-interface {v2, v0}, Ljava/lang/Comparable;->compareTo(Ljava/lang/Object;)I

    move-result v3

    if-lez v3, :cond_0

    .line 90
    move-object v0, v2

    .line 92
    .end local v2    # "x":Ljava/lang/Comparable;, "TT;"
    :cond_0
    goto :goto_0

    .line 93
    :cond_1
    return-object v0
.end method

.method public static rawSize(Ljava/util/List;)I
    .registers 2
    .param p0, "raw"    # Ljava/util/List;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "raw"
        }
    .end annotation

    .line 152
    const-string v0, "x"

    invoke-interface {p0, v0}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 153
    invoke-interface {p0}, Ljava/util/List;->size()I

    move-result v0

    return v0
.end method

.method public static size(Ljava/util/List;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "*>;)I"
        }
    .end annotation

    .line 114
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<*>;"
    invoke-interface {p0}, Ljava/util/List;->size()I

    move-result v0

    return v0
.end method

.method public static sum(Ljava/util/List;)D
    .registers 7
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "xs"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/util/List<",
            "+",
            "Ljava/lang/Number;",
            ">;)D"
        }
    .end annotation

    .line 98
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<+Ljava/lang/Number;>;"
    const-wide/16 v0, 0x0

    .line 99
    .local v0, "s":D
    invoke-interface {p0}, Ljava/util/List;->iterator()Ljava/util/Iterator;

    move-result-object v2

    :goto_0
    invoke-interface {v2}, Ljava/util/Iterator;->hasNext()Z

    move-result v3

    if-eqz v3, :cond_0

    invoke-interface {v2}, Ljava/util/Iterator;->next()Ljava/lang/Object;

    move-result-object v3

    check-cast v3, Ljava/lang/Number;

    .line 100
    .local v3, "n":Ljava/lang/Number;
    invoke-virtual {v3}, Ljava/lang/Number;->doubleValue()D

    move-result-wide v4

    add-double/2addr v0, v4

    .line 101
    .end local v3    # "n":Ljava/lang/Number;
    goto :goto_0

    .line 102
    :cond_0
    return-wide v0
.end method

.method public static throwIt(Ljava/lang/Exception;)V
    .registers 1
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "e"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<E:",
            "Ljava/lang/Exception;",
            ">(TE;)V^TE;"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/Exception;
        }
    .end annotation

    .line 146
    .local p0, "e":Ljava/lang/Exception;, "TE;"
    throw p0
.end method

.method public static toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "xs",
            "a"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<T:",
            "Ljava/lang/Object;",
            ">(",
            "Ljava/util/List<",
            "TT;>;[TT;)[TT;"
        }
    .end annotation

    .line 141
    .local p0, "xs":Ljava/util/List;, "Ljava/util/List<TT;>;"
    .local p1, "a":[Ljava/lang/Object;, "[TT;"
    invoke-interface {p0, p1}, Ljava/util/List;->toArray([Ljava/lang/Object;)[Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public static useAll()Ljava/lang/String;
    .registers 19

    .line 168
    new-instance v0, Lfx/java/generics/Generics$Box;

    const-string v1, "x"

    invoke-direct {v0, v1}, Lfx/java/generics/Generics$Box;-><init>(Ljava/lang/Object;)V

    .line 169
    .local v0, "b":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>;"
    new-instance v1, Lfx/java/generics/Generics$0;

    invoke-direct {v1}, Lfx/java/generics/Generics$0;-><init>()V

    invoke-virtual {v0, v1}, Lfx/java/generics/Generics$Box;->map(Ljava/util/function/Function;)Lfx/java/generics/Generics$Box;

    move-result-object v1

    .line 170
    .local v1, "len":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/Integer;>;"
    new-instance v2, Lfx/java/generics/Generics$Box$Ref;

    invoke-static {v0}, Ljava/util/Objects;->requireNonNull(Ljava/lang/Object;)Ljava/lang/Object;

    invoke-direct {v2, v0}, Lfx/java/generics/Generics$Box$Ref;-><init>(Lfx/java/generics/Generics$Box;)V

    .line 171
    .local v2, "ref":Lfx/java/generics/Generics$Box$Ref;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>.Ref;"
    new-instance v3, Lfx/java/generics/Generics$Pair;

    const/4 v4, 0x1

    invoke-static {v4}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v5

    const-string v6, "a"

    invoke-direct {v3, v6, v5}, Lfx/java/generics/Generics$Pair;-><init>(Ljava/lang/Comparable;Ljava/lang/Object;)V

    .line 172
    .local v3, "p":Lfx/java/generics/Generics$Pair;, "Lfx/java/generics/Generics$Pair<Ljava/lang/String;Ljava/lang/Integer;>;"
    new-instance v6, Lfx/java/generics/Generics$Leaf;

    invoke-direct {v6}, Lfx/java/generics/Generics$Leaf;-><init>()V

    .line 173
    .local v6, "leaf":Lfx/java/generics/Generics$Leaf;
    iput-object v6, v6, Lfx/java/generics/Generics$Leaf;->next:Lfx/java/generics/Generics$Node;

    .line 174
    const/4 v7, 0x3

    invoke-static {v7}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v7

    const/4 v8, 0x2

    invoke-static {v8}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v9

    filled-new-array {v7, v5, v9}, [Ljava/lang/Integer;

    move-result-object v9

    invoke-static {v9}, Lfx/java/generics/Generics;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v9

    .line 175
    .local v9, "ints":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Integer;>;"
    invoke-static {v9}, Lfx/java/generics/Generics;->max(Ljava/util/List;)Ljava/lang/Comparable;

    move-result-object v10

    check-cast v10, Ljava/lang/Integer;

    .line 176
    .local v10, "m":Ljava/lang/Integer;
    new-instance v11, Ljava/util/ArrayList;

    invoke-direct {v11}, Ljava/util/ArrayList;-><init>()V

    .line 177
    .local v11, "nums":Ljava/util/List;, "Ljava/util/List<Ljava/lang/Number;>;"
    invoke-static {v11, v8}, Lfx/java/generics/Generics;->fill(Ljava/util/List;I)V

    .line 178
    invoke-virtual {v2}, Lfx/java/generics/Generics$Box$Ref;->deref()Ljava/lang/Object;

    move-result-object v8

    check-cast v8, Ljava/lang/String;

    invoke-virtual {v1}, Lfx/java/generics/Generics$Box;->get()Ljava/lang/Object;

    move-result-object v12

    invoke-static {v12}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v12

    invoke-virtual {v3, v3}, Lfx/java/generics/Generics$Pair;->compareTo(Lfx/java/generics/Generics$Pair;)I

    move-result v13

    invoke-static {v11}, Lfx/java/generics/Generics;->sum(Ljava/util/List;)D

    move-result-wide v14

    invoke-static {v9}, Lfx/java/generics/Generics;->size(Ljava/util/List;)I

    move-result v4

    const/16 v17, 0x5

    move-object/from16 v18, v0

    .end local v0    # "b":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>;"
    .local v18, "b":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>;"
    invoke-static/range {v17 .. v17}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    invoke-static {v0, v5, v7}, Lfx/java/generics/Generics;->clamp(Ljava/lang/Number;Ljava/lang/Number;Ljava/lang/Number;)Ljava/lang/Number;

    move-result-object v0

    invoke-static {v0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    move-result-object v0

    const/4 v5, 0x1

    new-array v5, v5, [Ljava/util/List;

    const/4 v7, 0x0

    aput-object v9, v5, v7

    .line 179
    invoke-static {v5}, Lfx/java/generics/Generics;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v5

    invoke-static {v5}, Lfx/java/generics/Generics;->index(Ljava/util/List;)Ljava/util/Map;

    move-result-object v5

    invoke-interface {v5}, Ljava/util/Map;->size()I

    move-result v5

    new-array v7, v7, [Ljava/lang/Integer;

    invoke-static {v9, v7}, Lfx/java/generics/Generics;->toArray(Ljava/util/List;[Ljava/lang/Object;)[Ljava/lang/Object;

    move-result-object v7

    check-cast v7, [Ljava/lang/Integer;

    array-length v7, v7

    new-instance v16, Ljava/util/ArrayList;

    invoke-direct/range {v16 .. v16}, Ljava/util/ArrayList;-><init>()V

    move-object/from16 v17, v1

    .end local v1    # "len":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/Integer;>;"
    .local v17, "len":Lfx/java/generics/Generics$Box;, "Lfx/java/generics/Generics$Box<Ljava/lang/Integer;>;"
    invoke-static/range {v16 .. v16}, Lfx/java/generics/Generics;->rawSize(Ljava/util/List;)I

    move-result v1

    move-object/from16 v16, v2

    .end local v2    # "ref":Lfx/java/generics/Generics$Box$Ref;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>.Ref;"
    .local v16, "ref":Lfx/java/generics/Generics$Box$Ref;, "Lfx/java/generics/Generics$Box<Ljava/lang/String;>.Ref;"
    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v2, v8}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v12}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v13}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v14, v15}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v10}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v4}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v5}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v7}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    .line 178
    return-object v0
.end method
