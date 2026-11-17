.class public final Lj/Refl;
.super Ljava/lang/Object;

# $r and $s have the junk shape; poke writes $r through a resolved Field.setInt, and any
# writes through an unresolved one, which may denote every static under the strict rules.

.field private static $r:I
.field private static $s:I

.method public static tick()V
    .registers 1
    sget v0, Lj/Refl;->$r:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Lj/Refl;->$r:I
    sget v0, Lj/Refl;->$s:I
    add-int/lit8 v0, v0, 0x1
    sput v0, Lj/Refl;->$s:I
    return-void
.end method

.method public static poke()V
    .registers 3
    const-class v0, Lj/Refl;
    const-string v1, "$r"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x2
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    return-void
.end method

.method public static any(Ljava/lang/Object;Ljava/lang/String;)V
    .registers 5
    invoke-virtual {p0}, Ljava/lang/Object;->getClass()Ljava/lang/Class;
    move-result-object v0
    invoke-virtual {v0, p1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0x0
    const/4 v2, 0x1
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    return-void
.end method
