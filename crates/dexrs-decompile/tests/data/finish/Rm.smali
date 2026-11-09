# Rm<K extends Comparable<K>, V> extends AbstractMap<K, V> with only the erased form R8 left
# of put: its parameters narrow to (K, V), and its return must print as V too, since
# `Object put(K, V)` has the signature of Map's `V put(K, V)` and javac rejects its return
# type (docs/DECOMPILE.md §9). The returned Object takes an unchecked cast to V.
.class public final Lt/Rm;
.super Ljava/util/AbstractMap;
.source "SourceFile"

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<K::",
        "Ljava/lang/Comparable<",
        "TK;>;V:",
        "Ljava/lang/Object;",
        ">",
        "Ljava/util/AbstractMap<",
        "TK;TV;>;"
    }
.end annotation

.field private v:Ljava/lang/Object;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/util/AbstractMap;-><init>()V
    return-void
.end method

.method public final entrySet()Ljava/util/Set;
    .registers 1
    invoke-static {}, Ljava/util/Collections;->emptySet()Ljava/util/Set;
    move-result-object v0
    return-object v0
.end method

.method public final put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    .registers 4
    check-cast p1, Ljava/lang/Comparable;
    iget-object v0, p0, Lt/Rm;->v:Ljava/lang/Object;
    iput-object p2, p0, Lt/Rm;->v:Ljava/lang/Object;
    return-object v0
.end method
