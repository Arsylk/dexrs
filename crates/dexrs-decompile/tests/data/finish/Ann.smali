# An annotation type with a default and @Retention(RUNTIME): erased, it keeps both, which
# its uses (Use) rely on.
.class public interface abstract annotation Lt/Ann;
.super Ljava/lang/Object;
.implements Ljava/lang/annotation/Annotation;

.annotation system Ldalvik/annotation/AnnotationDefault;
    value = .subannotation Lt/Ann;
        level = 0x3
    .end subannotation
.end annotation

.annotation runtime Ljava/lang/annotation/Retention;
    value = .enum Ljava/lang/annotation/RetentionPolicy;->RUNTIME:Ljava/lang/annotation/RetentionPolicy;
.end annotation

.method public abstract level()I
.end method
