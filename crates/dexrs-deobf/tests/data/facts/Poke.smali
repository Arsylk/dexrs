# An unresolvable reflective write (DEOBF 4.3): Field.setInt on a field looked up on
# const-class Victim poisons every field of Victim, and no other.
.class public final Lf/Poke;
.super Ljava/lang/Object;

.method public static poke()V
    .registers 3
    const-class v0, Lf/Victim;
    const-string v1, "F"
    invoke-virtual {v0, v1}, Ljava/lang/Class;->getDeclaredField(Ljava/lang/String;)Ljava/lang/reflect/Field;
    move-result-object v0
    const/4 v1, 0
    const/4 v2, 5
    invoke-virtual {v0, v1, v2}, Ljava/lang/reflect/Field;->setInt(Ljava/lang/Object;I)V
    return-void
.end method
