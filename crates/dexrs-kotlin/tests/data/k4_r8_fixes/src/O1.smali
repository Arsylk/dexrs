.class public final synthetic Lfx/fix/O1$$ExternalSyntheticOutline0;
.super Ljava/lang/Object;

# Calls another outline class (mutual recursion with O2): must be refused.
.method public static a(I)V
    .registers 1
    invoke-static {p0}, Lfx/fix/O2$$ExternalSyntheticOutline0;->b(I)V
    invoke-static {p0}, Lfx/fix/O2$$ExternalSyntheticOutline0;->b(I)V
    return-void
.end method

# `sb.append("x"); return a;` -- `a` is read only by the terminator.
.method public static ret(Ljava/lang/Object;Ljava/lang/StringBuilder;)Ljava/lang/Object;
    .registers 3
    const-string v0, "x"
    invoke-virtual {p1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    return-object p0
.end method

# t1 = p0.hashCode(); t2 = p1.hashCode(); t3 = Math.abs(t1); return t2 - t3
.method public static order(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 5
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I
    move-result v1
    invoke-static {v0}, Ljava/lang/Math;->abs(I)I
    move-result v2
    sub-int v0, v1, v2
    return v0
.end method

# return p0.hashCode() + p1.hashCode()
.method public static sum(Ljava/lang/Object;Ljava/lang/Object;)I
    .registers 3
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    invoke-virtual {p1}, Ljava/lang/Object;->hashCode()I
    move-result v1
    add-int/2addr v0, v1
    return v0
.end method

# t = p0.hashCode(); u = -t (dead); return 0
.method public static dead(Ljava/lang/Object;)I
    .registers 3
    invoke-virtual {p0}, Ljava/lang/Object;->hashCode()I
    move-result v0
    neg-int v1, v0
    const/4 v0, 0x0
    return v0
.end method

# Throws with a non-void return type.
.method public static throwval(Ljava/lang/String;)Ljava/lang/Object;
    .registers 2
    new-instance v0, Ljava/lang/IllegalStateException;
    invoke-direct {v0, p0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V
    throw v0
.end method

# t = p0 & p1 (used twice): (t | p1) & t
.method public static bools(ZZ)Z
    .registers 4
    and-int v0, p0, p1
    or-int v1, v0, p1
    and-int/2addr v1, v0
    return v1
.end method

# Reads a field inherited from a package-private class.
.method public static inh(Lfx/fix/Sub;)I
    .registers 2
    iget v0, p0, Lfx/fix/Sub;->secret:I
    return v0
.end method
